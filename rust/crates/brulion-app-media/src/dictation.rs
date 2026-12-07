//! On-device dictation controller (`src/app/media/dictation.h`, `dictation.cpp`).
//!
//! Records speech as WAV into a temporary dictation folder with [`VoiceRecorder`] up to [`MAX_MS`],
//! previews text live while recording via [`LiveTranscript`] (`Partial` events), then transcribes
//! the full recording through [`Transcriber::transcribe_file`] (`Recognized` / `Failed` events)
//! and deletes the temporary WAV file once finished, cancelled, or cleaned up on the next start.

use std::collections::VecDeque;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_tr::tr;

use crate::host::MediaFs;
use crate::livetranscript::{LiveEvent, LiveTranscript};
use crate::recorder::{RecorderBackend, RecorderEvent, RecorderState, VoiceRecorder};
use crate::transcriber::{Transcriber, TranscriberEvent};

/// Default maximum dictation length (5 minutes): stops automatically and transcribes.
pub const MAX_MS: i64 = 5 * 60 * 1000;

/// Lifecycle state of [`Dictation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DictationState {
    #[default]
    Idle,
    Recording,
    Saving,
    Recognizing,
}

/// Signals emitted by [`Dictation`] (drained with [`Dictation::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationEvent {
    /// Text heard so far while recording (replaced by `Recognized` after the full pass).
    Partial(String),
    /// Final simplified transcript; dictation ended.
    Recognized(String),
    /// Dictation ended without text: `""` when cancelled, else a human-readable error message.
    Failed(String),
    /// `listening()` or `recognizing()` changed.
    ListeningChanged,
    ReadyChanged,
    /// `elapsed_ms()` changed.
    ElapsedChanged,
}

/// Speech-to-text dictation controller combining [`VoiceRecorder`], [`LiveTranscript`], and
/// [`Transcriber`] (`brulion::media::Dictation`).
pub struct Dictation {
    recorder: VoiceRecorder,
    live: LiveTranscript,
    fs: Rc<dyn MediaFs>,
    folder: String,
    language: String,
    file: String,
    state: DictationState,
    max_ms: i64,
    events: VecDeque<DictationEvent>,
}

impl fmt::Debug for Dictation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Dictation")
            .field("state", &self.state)
            .field("folder", &self.folder)
            .field("language", &self.language)
            .field("max_ms", &self.max_ms)
            .finish_non_exhaustive()
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        if self.state == DictationState::Recognizing && !self.file.is_empty() {
            let _ = self.fs.remove_file(&self.file);
        }
    }
}

impl Dictation {
    pub fn new(
        backend: Box<dyn RecorderBackend>,
        fs: Rc<dyn MediaFs>,
        clock: Arc<dyn Clock + Send + Sync>,
        folder: impl Into<String>,
        transcriber: Option<&mut Transcriber>,
    ) -> Self {
        let folder = folder.into();
        let mut recorder = VoiceRecorder::new(backend, Rc::clone(&fs), clock, folder.clone());
        recorder.set_wav_only(true);
        recorder.set_name_prefix("Dictation");
        let _ = recorder.take_events();
        let mut live = LiveTranscript::new();
        live.attach_recorder(&mut recorder, transcriber);
        let _ = live.take_events();
        Self {
            recorder,
            live,
            fs,
            folder,
            language: String::new(),
            file: String::new(),
            state: DictationState::Idle,
            max_ms: MAX_MS,
            events: VecDeque::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<DictationEvent> {
        self.events.drain(..).collect()
    }

    pub fn state(&self) -> DictationState {
        self.state
    }

    pub fn ready(&self, transcriber: Option<&Transcriber>) -> bool {
        transcriber.is_some_and(Transcriber::ready) && self.recorder.available()
    }

    pub fn listening(&self) -> bool {
        self.state == DictationState::Recording
    }

    pub fn recognizing(&self) -> bool {
        matches!(
            self.state,
            DictationState::Recognizing | DictationState::Saving
        )
    }

    pub fn elapsed_ms(&self) -> i64 {
        if matches!(
            self.state,
            DictationState::Recording | DictationState::Saving
        ) {
            self.recorder.duration_ms()
        } else {
            0
        }
    }

    pub fn max_ms(&self) -> i64 {
        self.max_ms
    }

    pub fn set_max_ms(&mut self, ms: i64) {
        self.max_ms = ms;
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: impl Into<String>) {
        let folder = folder.into();
        self.recorder.set_folder(folder.clone());
        self.folder = folder;
    }

    pub fn recorder(&self) -> &VoiceRecorder {
        &self.recorder
    }

    pub fn recorder_mut(&mut self) -> &mut VoiceRecorder {
        &mut self.recorder
    }

    pub fn live(&self) -> &LiveTranscript {
        &self.live
    }

    pub fn live_mut(&mut self) -> &mut LiveTranscript {
        &mut self.live
    }

    /// Starts dictation in BCP-47 `language` (e.g. `"pl-PL"` -> `"pl"`). Returns `false` when
    /// already active, recording is unavailable, or no speech model is ready.
    pub fn start(&mut self, language: &str, mut transcriber: Option<&mut Transcriber>) -> bool {
        if self.state != DictationState::Idle {
            return false;
        }
        if !self.recorder.available() {
            self.events.push_back(DictationEvent::Failed(tr!(
                "brulion::media::Dictation",
                "This version of Brulion cannot record."
            )));
            return false;
        }
        if !self.ready(transcriber.as_deref()) {
            self.events.push_back(DictationEvent::Failed(tr!(
                "brulion::media::Dictation",
                "No speech model is on this device: download one in Settings → AI → Speech."
            )));
            return false;
        }
        self.remove_leftovers();
        // "pl-PL" -> "pl": short dictations are heard better in a named language.
        self.language =
            brulion_util::unicode::to_lower(language.split('-').next().unwrap_or("").trim());
        self.live.set_preferred_language(self.language.clone());
        self.live
            .sync_transcriber(transcriber.as_deref(), Some(&mut self.recorder));
        self.set_state(DictationState::Recording);
        self.recorder.start();
        self.drain_recorder_events(transcriber.as_deref_mut());
        self.state != DictationState::Idle
    }

    /// Feeds 16-bit PCM samples into the recorder and processes all resulting recorder/live events.
    pub fn feed(&mut self, pcm16: &[u8], transcriber: Option<&mut Transcriber>) {
        self.recorder.feed(pcm16);
        self.drain_recorder_events(transcriber);
    }

    /// Processes any pending events from the internal [`VoiceRecorder`] (for async backends).
    pub fn poll_recorder(&mut self, transcriber: Option<&mut Transcriber>) {
        self.recorder.poll_backend();
        self.drain_recorder_events(transcriber);
    }

    /// Ends recording and begins full-pass transcription (cancels if still waiting for permission).
    pub fn stop(&mut self, mut transcriber: Option<&mut Transcriber>) {
        if self.state != DictationState::Recording {
            return;
        }
        if self.recorder.state() == RecorderState::Asking {
            self.cancel(transcriber);
            return;
        }
        self.recorder.stop();
        self.drain_recorder_events(transcriber.as_deref_mut());
    }

    /// Cancels an active dictation from any non-idle state, deleting its recording and emitting
    /// `DictationEvent::Failed("")`.
    pub fn cancel(&mut self, mut transcriber: Option<&mut Transcriber>) {
        match self.state {
            DictationState::Idle => return,
            DictationState::Recording | DictationState::Saving => {
                self.set_state(DictationState::Idle);
                self.recorder.cancel();
                self.drain_recorder_events(transcriber.as_deref_mut());
            }
            DictationState::Recognizing => {
                let file = std::mem::take(&mut self.file);
                self.set_state(DictationState::Idle);
                if let Some(t) = transcriber.as_deref_mut()
                    && t.is_queued(&file)
                {
                    t.cancel(&file);
                } else if !file.is_empty() {
                    let _ = self.fs.remove_file(&file);
                }
            }
        }
        self.events.push_back(DictationEvent::Failed(String::new()));
    }

    /// Cancels any active job on `transcriber` and removes its file before dropping `Dictation`.
    pub fn shutdown(&mut self, mut transcriber: Option<&mut Transcriber>) {
        if self.state == DictationState::Recognizing && !self.file.is_empty() {
            let file = std::mem::take(&mut self.file);
            if let Some(t) = transcriber.as_deref_mut() {
                t.cancel(&file);
            }
            let _ = self.fs.remove_file(&file);
        }
        self.live
            .shutdown(Some(&mut self.recorder), transcriber.as_deref_mut());
    }

    /// Forwards a [`TranscriberEvent`] to this dictation controller and its [`LiveTranscript`].
    pub fn on_transcriber_event(
        &mut self,
        event: &TranscriberEvent,
        mut transcriber: Option<&mut Transcriber>,
    ) {
        match event {
            TranscriberEvent::Heard {
                file,
                ok,
                text,
                error,
            } => self.on_heard(file, *ok, text, error),
            TranscriberEvent::LiveHeard { id, heard } => {
                self.live
                    .on_live_heard(*id, heard, transcriber.as_deref_mut());
                self.drain_live_events();
            }
            TranscriberEvent::ModelsChanged => {
                self.live
                    .sync_transcriber(transcriber.as_deref(), Some(&mut self.recorder));
                self.events.push_back(DictationEvent::ReadyChanged);
            }
            TranscriberEvent::LiveReadyChanged => {
                self.live
                    .sync_transcriber(transcriber.as_deref(), Some(&mut self.recorder));
            }
            _ => {}
        }
    }

    fn set_state(&mut self, state: DictationState) {
        if state == self.state {
            return;
        }
        self.state = state;
        self.events.push_back(DictationEvent::ListeningChanged);
        self.events.push_back(DictationEvent::ElapsedChanged);
    }

    fn remove_leftovers(&self) {
        for path in self.fs.list_files(&self.folder) {
            let _ = self.fs.remove_file(&path);
        }
    }

    fn drain_recorder_events(&mut self, mut transcriber: Option<&mut Transcriber>) {
        loop {
            let events = self.recorder.take_events();
            if events.is_empty() {
                break;
            }
            for event in events {
                match event {
                    RecorderEvent::StateChanged(state) => {
                        let metered = self.recorder.metered();
                        self.live
                            .on_recorder_state(state, metered, transcriber.as_deref_mut());
                        self.drain_live_events();
                        self.on_recorder_state(state, transcriber.as_deref_mut());
                    }
                    RecorderEvent::DurationChanged => {
                        self.events.push_back(DictationEvent::ElapsedChanged);
                        if self.state == DictationState::Recording
                            && self.recorder.duration_ms() >= self.max_ms
                        {
                            self.stop(transcriber.as_deref_mut());
                        }
                    }
                    RecorderEvent::Samples { samples, rate } => {
                        self.live
                            .on_samples(&samples, rate, transcriber.as_deref_mut());
                        self.drain_live_events();
                    }
                    RecorderEvent::LevelChanged
                    | RecorderEvent::NamePrefixChanged
                    | RecorderEvent::Finished(_)
                    | RecorderEvent::Failed(_) => {}
                }
            }
        }
    }

    fn drain_live_events(&mut self) {
        for event in self.live.take_events() {
            if event == LiveEvent::TextChanged && self.state == DictationState::Recording {
                let text = self.live.text();
                if !text.is_empty() {
                    self.events.push_back(DictationEvent::Partial(text));
                }
            }
        }
    }

    fn on_recorder_state(
        &mut self,
        state: RecorderState,
        mut transcriber: Option<&mut Transcriber>,
    ) {
        if self.state == DictationState::Recording
            && matches!(state, RecorderState::Denied | RecorderState::Failed)
        {
            let why = self.recorder.error().to_owned();
            self.set_state(DictationState::Idle);
            self.events.push_back(DictationEvent::Failed(why));
            return;
        }
        if self.state == DictationState::Recording && state == RecorderState::Saving {
            self.set_state(DictationState::Saving);
        }
        if matches!(
            self.state,
            DictationState::Recording | DictationState::Saving
        ) && state == RecorderState::Failed
        {
            let why = self.recorder.error().to_owned();
            self.set_state(DictationState::Idle);
            self.events.push_back(DictationEvent::Failed(why));
            return;
        }
        if matches!(
            self.state,
            DictationState::Recording | DictationState::Saving
        ) && state == RecorderState::Done
        {
            self.file = self.recorder.file_path().to_owned();
            self.set_state(DictationState::Recognizing);
            let language = if transcriber
                .as_deref()
                .is_some_and(|t| t.language() == "auto")
            {
                self.language.clone()
            } else {
                String::new()
            };
            let started = transcriber
                .as_deref_mut()
                .is_some_and(|t| t.transcribe_file(&self.file, &language));
            if !started {
                let file = std::mem::take(&mut self.file);
                let _ = self.fs.remove_file(&file);
                self.set_state(DictationState::Idle);
                self.events.push_back(DictationEvent::Failed(tr!(
                    "brulion::media::Dictation",
                    "The recording could not be heard: is a speech model on this device?"
                )));
            }
        }
    }

    fn on_heard(&mut self, file: &str, ok: bool, text: &str, error: &str) {
        let prefix = format!("{}/", self.folder);
        if !file.starts_with(&prefix) {
            return;
        }
        let _ = self.fs.remove_file(file);
        if file != self.file || self.state != DictationState::Recognizing {
            return;
        }
        self.file.clear();
        self.set_state(DictationState::Idle);
        if ok {
            self.events
                .push_back(DictationEvent::Recognized(brulion_qt::simplified(text)));
        } else {
            self.events
                .push_back(DictationEvent::Failed(error.to_owned()));
        }
    }
}
