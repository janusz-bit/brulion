//! Voice note recorder state machine (`src/app/media/voicerecorder.h`, `voicerecorder_p.h`,
//! `voicerecorder.cpp`, `voicerecorder_none.cpp`) and a pure-Rust WAV recording backend.
//!
//! States: `Idle` -> `Asking` -> `Recording` <-> `Paused` -> `Saving` -> `Done` (or `Denied` /
//! `Failed`, and back to `Idle` via [`VoiceRecorder::cancel`]). Recording stops automatically at
//! [`brulion_media::MAX_RECORDING_MS`].
//!
//! Platform audio capture and hardware encoders (Qt Multimedia `voicerecorder_qt.cpp`, browser
//! `MediaRecorder` `voicerecorder_wasm.cpp`, or Tauri/native plugins) plug in via
//! [`RecorderBackend`] and [`WavEncoder`]. Signals become [`RecorderEvent`]s drained with
//! [`VoiceRecorder::take_events`].

use std::collections::VecDeque;
use std::f64::consts::PI;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_media::{MAX_RECORDING_MS, meter_level_i16, recording_name, to_pcm16, wav_header};
use brulion_tr::tr;

use crate::host::MediaFs;

/// Number of recent microphone level readings kept for the level meter bars.
pub const LEVEL_COUNT: usize = 48;

/// Environment variable that switches recorders to a synthesized test voice instead of a
/// hardware microphone (used in UI self-tests and headless screenshots).
pub const TEST_MICROPHONE_VARIABLE: &str = "BRULION_TEST_MICROPHONE";

/// Lifecycle state of [`VoiceRecorder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecorderState {
    #[default]
    Idle,
    Asking,
    Recording,
    Paused,
    Saving,
    Done,
    Denied,
    Failed,
}

impl RecorderState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Asking => "asking",
            Self::Recording => "recording",
            Self::Paused => "paused",
            Self::Saving => "saving",
            Self::Done => "done",
            Self::Denied => "denied",
            Self::Failed => "failed",
        }
    }
}

/// Options handed to [`RecorderBackend::open`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenOptions {
    pub wav_only: bool,
    pub feed_rate: i32,
    pub feed_channels: i32,
    pub samples_wanted: bool,
    pub buffer_input: bool,
}

/// Metadata reported by [`RecorderBackend::open`] once recording starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedRecording {
    pub file_path: String,
    pub format: String,
    pub device: String,
    pub metered: bool,
    /// WAV written in place of an encoded file: transcode via [`WavEncoder`] once saved.
    pub encode_after: bool,
}

/// Events produced by a [`RecorderBackend`] toward [`VoiceRecorder`].
#[derive(Debug, Clone, PartialEq)]
pub enum BackendEvent {
    Permission(bool),
    Level(f64),
    Frames { frames: i64, rate: i32 },
    Samples { mono: Vec<f32>, rate: i32 },
    Duration(i64),
    Finished { ok: bool, error: String },
}

/// Narrow host trait for the platform audio capture backend (`VoiceRecorder::Backend`).
pub trait RecorderBackend {
    fn available(&self) -> bool;
    /// Requests microphone permission; reports via [`BackendEvent::Permission`] or
    /// [`VoiceRecorder::on_permission`].
    fn request_permission(&mut self);
    /// Opens the microphone (or test feed when `opts.feed_rate > 0`) and output file.
    /// `alloc_file` allocates a unique file path for a given extension (`"m4a"`, `"ogg"`, `"wav"`).
    fn open(
        &mut self,
        opts: &OpenOptions,
        alloc_file: &mut dyn FnMut(&str) -> String,
    ) -> Result<OpenedRecording, String>;
    fn pause(&mut self);
    fn resume(&mut self);
    /// Feeds 16-bit little-endian PCM samples when using a test feed.
    fn feed(&mut self, pcm16: &[u8]);
    /// Finalizes the output file; reports via [`BackendEvent::Finished`] or
    /// [`VoiceRecorder::on_backend_finished`].
    fn finish(&mut self);
    /// Stops recording immediately; the recorder deletes any partial file.
    fn abort(&mut self);
    /// Drains pending [`BackendEvent`]s.
    fn take_events(&mut self) -> Vec<BackendEvent>;
}

/// Optional post-recording WAV-to-M4A encoder (e.g., Android's `MediaCodec` when samples were
/// captured in-app for live transcription).
///
/// Completion is reported back via [`VoiceRecorder::on_wav_encoded`].
pub trait WavEncoder {
    fn start_encode(&mut self, wav_path: &str, m4a_path: &str);
}

/// Signals emitted by [`VoiceRecorder`] (drained with [`VoiceRecorder::take_events`]).
#[derive(Debug, Clone, PartialEq)]
pub enum RecorderEvent {
    StateChanged(RecorderState),
    LevelChanged,
    DurationChanged,
    NamePrefixChanged,
    Finished(String),
    Failed(String),
    /// Mono float samples in `[-1.0, 1.0]` at `rate` Hz (for [`crate::livetranscript::LiveTranscript`]).
    Samples {
        samples: Vec<f32>,
        rate: i32,
    },
}

/// Fallback [`RecorderBackend`] when recording is unavailable (`voicerecorder_none.cpp`).
#[derive(Debug, Default)]
pub struct NoRecorderBackend {
    events: VecDeque<BackendEvent>,
}

impl NoRecorderBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

impl RecorderBackend for NoRecorderBackend {
    fn available(&self) -> bool {
        false
    }

    fn request_permission(&mut self) {
        self.events.push_back(BackendEvent::Permission(false));
    }

    fn open(
        &mut self,
        _opts: &OpenOptions,
        _alloc_file: &mut dyn FnMut(&str) -> String,
    ) -> Result<OpenedRecording, String> {
        Err(tr!(
            "brulion::media::VoiceRecorder",
            "This version of Brulion cannot record."
        ))
    }

    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn feed(&mut self, _pcm16: &[u8]) {}

    fn finish(&mut self) {
        self.events.push_back(BackendEvent::Finished {
            ok: false,
            error: tr!(
                "brulion::media::VoiceRecorder",
                "This version of Brulion cannot record."
            ),
        });
    }

    fn abort(&mut self) {
        self.events.clear();
    }

    fn take_events(&mut self) -> Vec<BackendEvent> {
        self.events.drain(..).collect()
    }
}

/// Pure-Rust WAV recording backend over [`MediaFs`]: records fed 16-bit PCM samples, computes
/// peak meter levels and mono float chunks for live transcription, and writes a complete 16-bit
/// RIFF/WAVE file on finish.
pub struct WavRecorderBackend {
    fs: Rc<dyn MediaFs>,
    permission: Option<bool>,
    has_microphone: bool,
    device_name: String,
    rate: i32,
    channels: i32,
    file_path: String,
    pcm_data: Vec<u8>,
    open: bool,
    paused: bool,
    events: VecDeque<BackendEvent>,
}

impl fmt::Debug for WavRecorderBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WavRecorderBackend")
            .field("open", &self.open)
            .field("paused", &self.paused)
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("file_path", &self.file_path)
            .finish_non_exhaustive()
    }
}

impl WavRecorderBackend {
    pub fn new(fs: Rc<dyn MediaFs>) -> Self {
        Self {
            fs,
            permission: Some(true),
            has_microphone: false,
            device_name: String::new(),
            rate: 16000,
            channels: 1,
            file_path: String::new(),
            pcm_data: Vec::new(),
            open: false,
            paused: false,
            events: VecDeque::new(),
        }
    }

    /// Controls how [`RecorderBackend::request_permission`] answers: `Some(true)` grants
    /// immediately, `Some(false)` denies immediately, `None` leaves it pending until the host
    /// calls [`VoiceRecorder::on_permission`].
    pub fn set_permission(&mut self, permission: Option<bool>) {
        self.permission = permission;
    }

    /// Configures a simulated microphone device when not using `feed`.
    pub fn set_microphone(&mut self, device: Option<&str>) {
        match device {
            Some(name) => {
                self.has_microphone = true;
                self.device_name = name.to_owned();
            }
            None => {
                self.has_microphone = false;
                self.device_name.clear();
            }
        }
    }
}

impl RecorderBackend for WavRecorderBackend {
    fn available(&self) -> bool {
        true
    }

    fn request_permission(&mut self) {
        if let Some(granted) = self.permission {
            self.events.push_back(BackendEvent::Permission(granted));
        }
    }

    fn open(
        &mut self,
        opts: &OpenOptions,
        alloc_file: &mut dyn FnMut(&str) -> String,
    ) -> Result<OpenedRecording, String> {
        self.abort();
        let (rate, channels, device) = if opts.feed_rate > 0 {
            (opts.feed_rate, opts.feed_channels.max(1), "test".to_owned())
        } else if self.has_microphone {
            (16000, 1, self.device_name.clone())
        } else {
            return Err(tr!(
                "brulion::media::VoiceRecorder",
                "This device has no microphone."
            ));
        };
        let path = alloc_file("wav");
        let header = wav_header(rate, channels, 0);
        if let Err(err) = self.fs.write_file(&path, &header) {
            return Err(tr!(
                "brulion::media::VoiceRecorder",
                "The recording cannot be written: %1",
                err
            ));
        }
        self.rate = rate;
        self.channels = channels;
        self.file_path = path.clone();
        self.pcm_data.clear();
        self.open = true;
        self.paused = false;
        Ok(OpenedRecording {
            file_path: path,
            format: "wav".to_owned(),
            device,
            metered: true,
            encode_after: !opts.wav_only,
        })
    }

    fn pause(&mut self) {
        self.paused = true;
        self.events.push_back(BackendEvent::Level(0.0));
    }

    fn resume(&mut self) {
        self.paused = false;
    }

    fn feed(&mut self, pcm16: &[u8]) {
        if !self.open || self.paused || pcm16.is_empty() || self.channels <= 0 {
            return;
        }
        let channels = self.channels as usize;
        let bytes_per_frame = channels * 2;
        let frames = pcm16.len() / bytes_per_frame;
        if frames == 0 {
            return;
        }
        let whole = &pcm16[..frames * bytes_per_frame];
        let samples_i16: Vec<i16> = whole
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| i16::from_le_bytes(b))
            .collect();
        let level = meter_level_i16(&samples_i16);
        self.events.push_back(BackendEvent::Level(level));

        let mut mono = Vec::with_capacity(frames);
        for frame in samples_i16.chunks_exact(channels) {
            let mut sum = 0.0f32;
            for &s in frame {
                sum += f32::from(s) / 32768.0;
            }
            mono.push(sum / channels as f32);
        }
        self.events.push_back(BackendEvent::Samples {
            mono,
            rate: self.rate,
        });

        self.pcm_data.extend_from_slice(whole);
        self.events.push_back(BackendEvent::Frames {
            frames: frames as i64,
            rate: self.rate,
        });
    }

    fn finish(&mut self) {
        if !self.open {
            self.events.push_back(BackendEvent::Finished {
                ok: false,
                error: tr!("brulion::media::VoiceRecorder", "Nothing was recorded."),
            });
            return;
        }
        let mut full = wav_header(self.rate, self.channels, self.pcm_data.len() as i64);
        full.extend_from_slice(&self.pcm_data);
        let write = self.fs.write_file(&self.file_path, &full);
        self.open = false;
        self.paused = false;
        self.pcm_data.clear();
        match write {
            Ok(()) => self.events.push_back(BackendEvent::Finished {
                ok: true,
                error: String::new(),
            }),
            Err(error) => self
                .events
                .push_back(BackendEvent::Finished { ok: false, error }),
        }
    }

    fn abort(&mut self) {
        self.open = false;
        self.paused = false;
        self.pcm_data.clear();
        self.events.clear();
    }

    fn take_events(&mut self) -> Vec<BackendEvent> {
        self.events.drain(..).collect()
    }
}

/// Whether the system's own direct recorder should write the file directly (no samples passed
/// through the app): only when no buffer-input encoder opened, WAV was not requested, a real
/// microphone is recording (not the test feed), and nobody wants live samples.
pub fn system_records(
    encoder_opened: bool,
    wav_only: bool,
    fed: bool,
    samples_wanted: bool,
) -> bool {
    !encoder_opened && !wav_only && !fed && !samples_wanted
}

/// Generates one 100 ms piece (4800 frames at 48 kHz mono, 16-bit little-endian PCM) of the
/// synthesized test microphone voice (`VoiceRecorder::feedTestVoice()`).
pub fn test_voice_chunk(start_frame: i64) -> Vec<u8> {
    const FRAMES: usize = 4800;
    let mut piece = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        let t = (start_frame + i as i64) as f64 / 48000.0;
        let envelope = 0.15 + 0.6 * (PI * t * 1.3).sin().powi(2);
        piece.push((envelope * (2.0 * PI * 220.0 * t).sin()) as f32);
    }
    to_pcm16(&piece)
}

fn allocate_recording_file(
    folder: &str,
    prefix: &str,
    clock: &dyn Clock,
    fs: &dyn MediaFs,
    extension: &str,
) -> String {
    let _ = fs.create_dir_all(folder);
    let name = recording_name(prefix, clock.now_local(), extension);
    let mut path = format!("{folder}/{name}");
    if !fs.exists(&path) {
        return path;
    }
    let stem = if extension.is_empty() {
        name.as_str()
    } else {
        let suffix = format!(".{extension}");
        name.strip_suffix(&suffix).unwrap_or(&name)
    };
    let mut index = 2u32;
    while fs.exists(&path) {
        path = if extension.is_empty() {
            format!("{folder}/{stem} {index}")
        } else {
            format!("{folder}/{stem} {index}.{extension}")
        };
        index += 1;
    }
    path
}

/// Voice note recorder controller (`brulion::media::VoiceRecorder`).
pub struct VoiceRecorder {
    backend: Box<dyn RecorderBackend>,
    fs: Rc<dyn MediaFs>,
    clock: Arc<dyn Clock + Send + Sync>,
    wav_encoder: Option<Box<dyn WavEncoder>>,
    state: RecorderState,
    levels: Vec<f64>,
    duration_ms: i64,
    frames: i64,
    error: String,
    file_path: String,
    format: String,
    device: String,
    metered: bool,
    name_prefix: String,
    folder: String,
    wav_only: bool,
    samples_wanted: bool,
    buffer_input: bool,
    encode_after: bool,
    feed_rate: i32,
    feed_channels: i32,
    test_voice_enabled: bool,
    test_voice_active: bool,
    test_frames: i64,
    pending_removals: Vec<(String, u32)>,
    events: VecDeque<RecorderEvent>,
}

impl fmt::Debug for VoiceRecorder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VoiceRecorder")
            .field("available", &self.available())
            .field("state", &self.state)
            .field("duration_ms", &self.duration_ms)
            .field("file_path", &self.file_path)
            .field("format", &self.format)
            .field("metered", &self.metered)
            .finish_non_exhaustive()
    }
}

impl Drop for VoiceRecorder {
    fn drop(&mut self) {
        if matches!(
            self.state,
            RecorderState::Recording | RecorderState::Paused | RecorderState::Saving
        ) {
            self.backend.abort();
            if !self.file_path.is_empty() {
                let _ = self.fs.remove_file(&self.file_path);
            }
        }
    }
}

impl VoiceRecorder {
    pub fn new(
        backend: Box<dyn RecorderBackend>,
        fs: Rc<dyn MediaFs>,
        clock: Arc<dyn Clock + Send + Sync>,
        folder: impl Into<String>,
    ) -> Self {
        Self {
            backend,
            fs,
            clock,
            wav_encoder: None,
            state: RecorderState::Idle,
            levels: Vec::new(),
            duration_ms: 0,
            frames: 0,
            error: String::new(),
            file_path: String::new(),
            format: String::new(),
            device: String::new(),
            metered: true,
            name_prefix: "Recording".to_owned(),
            folder: folder.into(),
            wav_only: false,
            samples_wanted: false,
            buffer_input: true,
            encode_after: false,
            feed_rate: 0,
            feed_channels: 0,
            test_voice_enabled: false,
            test_voice_active: false,
            test_frames: 0,
            pending_removals: Vec::new(),
            events: VecDeque::new(),
        }
    }

    /// Enables the synthesized test microphone voice (48 kHz mono, driven via
    /// [`VoiceRecorder::fire_test_voice_timer`] every 100 ms while
    /// [`VoiceRecorder::test_voice_active`] is `true`).
    pub fn enable_test_voice(&mut self) {
        if self.available() {
            self.use_feed(48000, 1);
            self.test_voice_enabled = true;
        }
    }

    pub fn test_voice_active(&self) -> bool {
        self.test_voice_active
    }

    /// Feeds one 100 ms synthesized voice chunk when the test-voice timer fires.
    pub fn fire_test_voice_timer(&mut self) {
        if !self.test_voice_active || self.state != RecorderState::Recording {
            return;
        }
        let chunk = test_voice_chunk(self.test_frames);
        self.test_frames += 4800;
        self.feed(&chunk);
    }

    pub fn take_events(&mut self) -> Vec<RecorderEvent> {
        self.events.drain(..).collect()
    }

    pub fn available(&self) -> bool {
        self.backend.available()
    }

    pub fn state(&self) -> RecorderState {
        self.state
    }

    pub fn level(&self) -> f64 {
        self.levels.last().copied().unwrap_or(0.0)
    }

    pub fn levels(&self) -> &[f64] {
        &self.levels
    }

    pub fn duration_ms(&self) -> i64 {
        self.duration_ms
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn file_path(&self) -> &str {
        &self.file_path
    }

    pub fn format(&self) -> &str {
        &self.format
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    pub fn metered(&self) -> bool {
        self.metered
    }

    pub fn name_prefix(&self) -> &str {
        &self.name_prefix
    }

    pub fn set_name_prefix(&mut self, prefix: impl Into<String>) {
        let prefix = prefix.into();
        if prefix == self.name_prefix {
            return;
        }
        self.name_prefix = prefix;
        self.events.push_back(RecorderEvent::NamePrefixChanged);
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: impl Into<String>) {
        self.folder = folder.into();
    }

    /// Uses a test PCM feed instead of a hardware microphone (no permission requested).
    pub fn use_feed(&mut self, rate: i32, channels: i32) {
        self.feed_rate = rate;
        self.feed_channels = channels;
    }

    /// Feeds 16-bit little-endian PCM samples while recording or paused.
    pub fn feed(&mut self, pcm16: &[u8]) {
        if matches!(self.state, RecorderState::Recording | RecorderState::Paused) {
            self.backend.feed(pcm16);
            self.poll_backend();
        }
    }

    pub fn set_wav_only(&mut self, wav_only: bool) {
        self.wav_only = wav_only;
    }

    pub fn wav_only(&self) -> bool {
        self.wav_only
    }

    pub fn set_samples_wanted(&mut self, wanted: bool) {
        self.samples_wanted = wanted;
    }

    pub fn samples_wanted(&self) -> bool {
        self.samples_wanted
    }

    pub fn set_buffer_input(&mut self, on: bool) {
        self.buffer_input = on;
    }

    pub fn buffer_input(&self) -> bool {
        self.buffer_input
    }

    pub fn set_wav_encoder(&mut self, encoder: Option<Box<dyn WavEncoder>>) {
        self.wav_encoder = encoder;
    }

    /// Starts asking for microphone permission and recording (from `Idle`, `Done`, `Failed`, or
    /// `Denied`).
    pub fn start(&mut self) {
        if matches!(
            self.state,
            RecorderState::Asking
                | RecorderState::Recording
                | RecorderState::Paused
                | RecorderState::Saving
        ) {
            return;
        }
        if !self.available() {
            let msg = tr!(
                "brulion::media::VoiceRecorder",
                "This version of Brulion cannot record."
            );
            self.set_state(RecorderState::Failed, &msg);
            self.events.push_back(RecorderEvent::Failed(msg));
            return;
        }
        self.clear_recording();
        if self.feed_rate > 0 {
            self.begin();
            return;
        }
        self.set_state(RecorderState::Asking, "");
        self.backend.request_permission();
        self.poll_backend();
    }

    pub fn pause(&mut self) {
        if self.state != RecorderState::Recording {
            return;
        }
        self.backend.pause();
        self.poll_backend();
        self.set_state(RecorderState::Paused, "");
    }

    pub fn resume(&mut self) {
        if self.state != RecorderState::Paused {
            return;
        }
        self.backend.resume();
        self.poll_backend();
        self.set_state(RecorderState::Recording, "");
    }

    /// Stops recording and finalizes the output file (`Saving` -> `Done` or `Failed`).
    pub fn stop(&mut self) {
        if !matches!(self.state, RecorderState::Recording | RecorderState::Paused) {
            return;
        }
        self.set_state(RecorderState::Saving, "");
        self.test_voice_active = false;
        self.backend.finish();
        self.poll_backend();
    }

    /// Aborts any active recording, removes its unfinished file, and returns to `Idle`.
    pub fn cancel(&mut self) {
        self.test_voice_active = false;
        if matches!(
            self.state,
            RecorderState::Recording | RecorderState::Paused | RecorderState::Saving
        ) {
            self.backend.abort();
        }
        if !self.file_path.is_empty() && self.state != RecorderState::Done {
            self.remove_when_free(self.file_path.clone());
        }
        self.file_path.clear();
        self.levels.clear();
        self.duration_ms = 0;
        self.frames = 0;
        self.encode_after = false;
        self.events.push_back(RecorderEvent::LevelChanged);
        self.events.push_back(RecorderEvent::DurationChanged);
        self.set_state(RecorderState::Idle, "");
    }

    /// Whether cancelled recording files are waiting to be removed (e.g. still held open briefly
    /// by a Windows encoder); the host should call [`VoiceRecorder::retry_removals`] every 100 ms.
    pub fn has_pending_removals(&self) -> bool {
        !self.pending_removals.is_empty()
    }

    /// Retries removing files that could not be deleted immediately on cancel.
    pub fn retry_removals(&mut self) {
        let pending = std::mem::take(&mut self.pending_removals);
        for (path, attempts_left) in pending {
            if self.fs.remove_file(&path).is_ok() || !self.fs.exists(&path) || attempts_left <= 1 {
                continue;
            }
            self.pending_removals.push((path, attempts_left - 1));
        }
    }

    fn remove_when_free(&mut self, path: String) {
        if self.fs.remove_file(&path).is_ok() || !self.fs.exists(&path) {
            return;
        }
        self.pending_removals.push((path, 50));
    }

    /// Delivers an asynchronous microphone permission decision.
    pub fn on_permission(&mut self, granted: bool) {
        if self.state != RecorderState::Asking {
            return;
        }
        if !granted {
            let msg = tr!(
                "brulion::media::VoiceRecorder",
                "Brulion may not use the microphone."
            );
            self.set_state(RecorderState::Denied, &msg);
            self.events.push_back(RecorderEvent::Failed(msg));
            return;
        }
        self.begin();
    }

    /// Delivers an asynchronous backend completion.
    pub fn on_backend_finished(&mut self, ok: bool, error: &str) {
        self.saved(ok, error);
    }

    /// Delivers completion of the post-recording WAV-to-M4A [`WavEncoder`].
    pub fn on_wav_encoded(&mut self, wav: &str, m4a: &str, ok: bool, error: &str) {
        if self.state != RecorderState::Saving || self.file_path != wav {
            let _ = self.fs.remove_file(m4a);
            return;
        }
        let m4a_size = self.fs.file_stat(m4a).map_or(0, |s| s.size);
        if ok && m4a_size > 0 {
            let _ = self.fs.remove_file(wav);
            self.file_path = m4a.to_owned();
            self.format = "m4a".to_owned();
        } else {
            log::warn!(target: "brulion.media.recorder", "the recording stays WAV: {error}");
            let _ = self.fs.remove_file(m4a);
        }
        self.set_state(RecorderState::Done, "");
        self.events
            .push_back(RecorderEvent::Finished(self.file_path.clone()));
    }

    /// Drains any pending events from the [`RecorderBackend`].
    pub fn poll_backend(&mut self) {
        let events = self.backend.take_events();
        for event in events {
            self.on_backend_event(event);
        }
    }

    /// Processes a single event from the [`RecorderBackend`].
    pub fn on_backend_event(&mut self, event: BackendEvent) {
        match event {
            BackendEvent::Permission(granted) => self.on_permission(granted),
            BackendEvent::Level(level) => self.push_level(level),
            BackendEvent::Frames { frames, rate } => self.add_frames(frames, rate),
            BackendEvent::Samples { mono, rate } => {
                if !mono.is_empty() && rate > 0 {
                    self.events.push_back(RecorderEvent::Samples {
                        samples: mono,
                        rate,
                    });
                }
            }
            BackendEvent::Duration(ms) => self.set_duration(ms),
            BackendEvent::Finished { ok, error } => self.saved(ok, &error),
        }
    }

    fn set_state(&mut self, state: RecorderState, error: &str) {
        if state == self.state && error == self.error {
            return;
        }
        self.state = state;
        self.error = error.to_owned();
        self.events.push_back(RecorderEvent::StateChanged(state));
    }

    fn clear_recording(&mut self) {
        self.levels.clear();
        self.duration_ms = 0;
        self.frames = 0;
        self.file_path.clear();
        self.format.clear();
        self.metered = true;
        self.encode_after = false;
        self.events.push_back(RecorderEvent::LevelChanged);
        self.events.push_back(RecorderEvent::DurationChanged);
    }

    fn begin(&mut self) {
        let opts = OpenOptions {
            wav_only: self.wav_only,
            feed_rate: self.feed_rate,
            feed_channels: self.feed_channels,
            samples_wanted: self.samples_wanted,
            buffer_input: self.buffer_input,
        };
        let folder = self.folder.clone();
        let prefix = self.name_prefix.clone();
        let clock = Arc::clone(&self.clock);
        let fs = Rc::clone(&self.fs);
        let mut alloc_file =
            |extension: &str| allocate_recording_file(&folder, &prefix, &*clock, &*fs, extension);
        match self.backend.open(&opts, &mut alloc_file) {
            Ok(opened) => {
                self.file_path = opened.file_path;
                self.format = opened.format;
                self.device = opened.device;
                self.metered = opened.metered;
                self.encode_after = opened.encode_after;
                self.set_state(RecorderState::Recording, "");
                if self.test_voice_enabled {
                    self.test_frames = 0;
                    self.test_voice_active = true;
                }
                self.poll_backend();
            }
            Err(problem) => {
                if !self.file_path.is_empty() {
                    let _ = self.fs.remove_file(&self.file_path);
                }
                self.file_path.clear();
                self.set_state(RecorderState::Failed, &problem);
                self.events.push_back(RecorderEvent::Failed(problem));
            }
        }
    }

    fn saved(&mut self, ok: bool, error: &str) {
        if self.state != RecorderState::Saving {
            return;
        }
        if !ok || self.duration_ms <= 0 {
            if !self.file_path.is_empty() {
                let _ = self.fs.remove_file(&self.file_path);
            }
            self.file_path.clear();
            let why = if !ok {
                error.to_owned()
            } else {
                tr!("brulion::media::VoiceRecorder", "Nothing was recorded.")
            };
            self.set_state(RecorderState::Failed, &why);
            self.events.push_back(RecorderEvent::Failed(why));
            return;
        }
        if self.encode_after && self.wav_encoder.is_some() {
            let wav = self.file_path.clone();
            let m4a = wav
                .strip_suffix("wav")
                .map_or_else(|| format!("{wav}.m4a"), |base| format!("{base}m4a"));
            if let Some(encoder) = self.wav_encoder.as_mut() {
                encoder.start_encode(&wav, &m4a);
            }
            return;
        }
        self.set_state(RecorderState::Done, "");
        self.events
            .push_back(RecorderEvent::Finished(self.file_path.clone()));
    }

    fn push_level(&mut self, level: f64) {
        self.levels.push(level);
        if self.levels.len() > LEVEL_COUNT {
            let excess = self.levels.len() - LEVEL_COUNT;
            self.levels.drain(..excess);
        }
        self.events.push_back(RecorderEvent::LevelChanged);
    }

    fn set_duration(&mut self, ms: i64) {
        if ms == self.duration_ms {
            return;
        }
        self.duration_ms = ms;
        self.events.push_back(RecorderEvent::DurationChanged);
        if self.duration_ms >= MAX_RECORDING_MS && self.state == RecorderState::Recording {
            self.stop();
        }
    }

    fn add_frames(&mut self, frames: i64, rate: i32) {
        if rate <= 0 {
            return;
        }
        self.frames += frames;
        let ms = self.frames * 1000 / i64::from(rate);
        if ms / 100 != self.duration_ms / 100 || ms < self.duration_ms {
            self.duration_ms = ms;
            self.events.push_back(RecorderEvent::DurationChanged);
        } else {
            self.duration_ms = ms;
        }
        if self.duration_ms >= MAX_RECORDING_MS && self.state == RecorderState::Recording {
            self.stop();
        }
    }
}
