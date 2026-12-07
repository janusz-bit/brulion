//! Text while recording (`src/app/media/livetranscript.h`, `livetranscript.cpp`).
//!
//! Collects mono float samples from [`VoiceRecorder`] into growing windows
//! ([`brulion_speech::LiveWindows`]) and asks [`Transcriber::hear_live`] to recognize each window
//! fast. Locks onto the detected language from the first window containing speech when the speech
//! setting is `"auto"`, and disables live preview for the current recording (marking the model
//! slow via [`Transcriber::mark_live_slow`]) if two windows arrive more than [`LATE_MS`] behind
//! the recording.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_speech::{LiveRules, LiveWindows, Window, known_language, spoken_segments, text_tail};

use crate::recorder::{RecorderState, VoiceRecorder};
use crate::transcriber::{LiveGuard, LiveHeard, LiveRequestId, Transcriber};

/// A window arriving more than this many milliseconds behind the recording twice marks the model
/// too slow for live preview.
pub const LATE_MS: i64 = 10_000;

/// Default maximum character length (UTF-16 units) of [`LiveTranscript::tail`].
pub const DEFAULT_TAIL_CHARS: i32 = 280;

/// Status of [`LiveTranscript`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LiveStatus {
    #[default]
    Off,
    Waiting,
    Hearing,
    Slow,
}

impl LiveStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Waiting => "waiting",
            Self::Hearing => "hearing",
            Self::Slow => "slow",
        }
    }
}

/// Signals emitted by [`LiveTranscript`] (drained with [`LiveTranscript::take_events`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveEvent {
    EnabledChanged,
    TextChanged,
    StatusChanged,
}

#[derive(Debug)]
struct InFlight {
    id: LiveRequestId,
    generation: u64,
    window: Window,
    cancel: Arc<AtomicBool>,
    _guard: LiveGuard,
}

/// Live-transcript preview controller (`brulion::media::LiveTranscript`).
#[derive(Debug)]
pub struct LiveTranscript {
    enabled: bool,
    live: Option<LiveWindows>,
    rules: LiveRules,
    status: LiveStatus,
    language: String,
    preferred: String,
    tail_chars: i32,
    windows: usize,
    late: u32,
    late_ms: i64,
    in_flight: Option<InFlight>,
    recording: bool,
    recorder_attached: bool,
    recorder_metered: bool,
    rate: i32,
    generation: u64,
    events: VecDeque<LiveEvent>,
}

impl Default for LiveTranscript {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LiveTranscript {
    fn drop(&mut self) {
        if let Some(in_flight) = self.in_flight.take() {
            in_flight.cancel.store(true, Ordering::SeqCst);
        }
    }
}

impl LiveTranscript {
    pub fn new() -> Self {
        Self {
            enabled: true,
            live: None,
            rules: LiveRules::default(),
            status: LiveStatus::Off,
            language: String::new(),
            preferred: String::new(),
            tail_chars: DEFAULT_TAIL_CHARS,
            windows: 0,
            late: 0,
            late_ms: LATE_MS,
            in_flight: None,
            recording: false,
            recorder_attached: false,
            recorder_metered: false,
            rate: 0,
            generation: 0,
            events: VecDeque::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<LiveEvent> {
        self.events.drain(..).collect()
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(
        &mut self,
        on: bool,
        recorder: Option<&mut VoiceRecorder>,
        transcriber: Option<&Transcriber>,
    ) {
        if on == self.enabled {
            return;
        }
        self.enabled = on;
        self.update_wanted(recorder, transcriber);
        self.events.push_back(LiveEvent::EnabledChanged);
        if self.recording && self.status != LiveStatus::Slow {
            let next = if self.can_hear(transcriber) {
                if self.windows > 0 {
                    LiveStatus::Hearing
                } else {
                    LiveStatus::Waiting
                }
            } else {
                LiveStatus::Off
            };
            self.set_status(next);
        }
    }

    pub fn text(&self) -> String {
        self.live
            .as_ref()
            .map_or_else(String::new, LiveWindows::text)
    }

    pub fn committed(&self) -> &str {
        self.live.as_ref().map_or("", LiveWindows::committed)
    }

    pub fn tentative(&self) -> &str {
        self.live.as_ref().map_or("", LiveWindows::tentative)
    }

    pub fn tail(&self) -> String {
        text_tail(&self.text(), self.tail_chars)
    }

    pub fn tail_chars(&self) -> i32 {
        self.tail_chars
    }

    pub fn set_tail_chars(&mut self, chars: i32) {
        if chars == self.tail_chars {
            return;
        }
        self.tail_chars = chars;
        self.events.push_back(LiveEvent::TextChanged);
    }

    pub fn status(&self) -> LiveStatus {
        self.status
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn windows(&self) -> usize {
        self.windows
    }

    /// Preferred language when the speech settings are `"auto"` (e.g. from the chat's language).
    pub fn set_preferred_language(&mut self, language: impl Into<String>) {
        self.preferred = language.into();
    }

    pub fn set_rules(&mut self, rules: LiveRules) {
        self.rules = rules;
    }

    pub fn set_late_ms(&mut self, ms: i64) {
        self.late_ms = ms;
    }

    /// Whether the recorder should capture samples in-app for live preview.
    pub fn samples_wanted(&self, transcriber: Option<&Transcriber>) -> bool {
        self.enabled && transcriber.is_some_and(Transcriber::live_ready)
    }

    /// Attaches a [`VoiceRecorder`], syncing `samples_wanted` and current recorder state.
    pub fn attach_recorder(
        &mut self,
        recorder: &mut VoiceRecorder,
        mut transcriber: Option<&mut Transcriber>,
    ) {
        self.end(transcriber.as_deref_mut());
        self.recorder_attached = true;
        self.recorder_metered = recorder.metered();
        let wanted = self.samples_wanted(transcriber.as_deref());
        recorder.set_samples_wanted(wanted);
        let state = recorder.state();
        let metered = recorder.metered();
        self.on_recorder_state(state, metered, transcriber);
    }

    /// Detaches the current [`VoiceRecorder`], clearing `samples_wanted` and ending any active
    /// live session.
    pub fn detach_recorder(
        &mut self,
        recorder: &mut VoiceRecorder,
        transcriber: Option<&mut Transcriber>,
    ) {
        recorder.set_samples_wanted(false);
        self.recorder_attached = false;
        self.recorder_metered = false;
        self.end(transcriber);
    }

    /// Syncs `samples_wanted` and status after attaching or changing the [`Transcriber`], or when
    /// `TranscriberEvent::LiveReadyChanged` fires.
    pub fn sync_transcriber(
        &mut self,
        transcriber: Option<&Transcriber>,
        recorder: Option<&mut VoiceRecorder>,
    ) {
        self.update_wanted(recorder, transcriber);
        if self.recording && self.status != LiveStatus::Slow {
            let next = if self.can_hear(transcriber) {
                if self.windows > 0 {
                    LiveStatus::Hearing
                } else {
                    LiveStatus::Waiting
                }
            } else {
                LiveStatus::Off
            };
            self.set_status(next);
        }
    }

    /// Handles a state change from the attached [`VoiceRecorder`].
    pub fn on_recorder_state(
        &mut self,
        state: RecorderState,
        metered: bool,
        transcriber: Option<&mut Transcriber>,
    ) {
        self.recorder_attached = true;
        self.recorder_metered = metered;
        let recording = matches!(state, RecorderState::Recording | RecorderState::Paused);
        if recording && !self.recording {
            self.start(transcriber.as_deref());
        } else if !recording && self.recording {
            self.end(transcriber);
        }
    }

    /// Feeds mono float samples from the recorder and schedules the next live window when due.
    pub fn on_samples(
        &mut self,
        samples: &[f32],
        rate: i32,
        transcriber: Option<&mut Transcriber>,
    ) {
        if !self.recording || rate <= 0 {
            return;
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if rate != self.rate {
            self.rate = rate;
            if live.recorded_ms() == 0 {
                self.live = Some(LiveWindows::with_rules(rate, self.rules));
            }
        }
        if let Some(live) = self.live.as_mut() {
            live.append(samples);
        }
        if let Some(transcriber) = transcriber {
            self.hear_next(transcriber);
        }
    }

    /// Handles a completed [`crate::transcriber::TranscriberEvent::LiveHeard`] result.
    pub fn on_live_heard(
        &mut self,
        id: LiveRequestId,
        heard: &LiveHeard,
        transcriber: Option<&mut Transcriber>,
    ) {
        if self.in_flight.as_ref().is_none_or(|f| f.id != id) {
            return;
        }
        let in_flight = self.in_flight.take().expect("checked above");
        if in_flight.generation != self.generation || self.live.is_none() {
            return;
        }
        if heard.ok {
            let behind = {
                let live = self.live.as_mut().expect("checked above");
                live.heard(&in_flight.window, &heard.segments);
                live.recorded_ms() - live.ms_of(in_flight.window.to)
            };
            self.windows += 1;
            if self.language.is_empty()
                && !heard.language.is_empty()
                && !spoken_segments(&heard.segments).is_empty()
            {
                self.language = heard.language.clone();
            }
            self.status = LiveStatus::Hearing;
            self.events.push_back(LiveEvent::StatusChanged);
            self.events.push_back(LiveEvent::TextChanged);
            if behind > self.late_ms {
                self.late += 1;
                if self.late >= 2 {
                    log::info!(
                        target: "brulion.speech.live",
                        "text while recording is {} s behind: given up for this recording",
                        behind / 1000
                    );
                    self.set_status(LiveStatus::Slow);
                    if let Some(t) = transcriber {
                        t.mark_live_slow(&heard.model_id);
                    }
                    return;
                }
            }
        }
        if let Some(t) = transcriber {
            self.hear_next(t);
        }
    }

    /// Cleanly tears down any in-flight live window and clears `samples_wanted` on `recorder`.
    pub fn shutdown(
        &mut self,
        recorder: Option<&mut VoiceRecorder>,
        transcriber: Option<&mut Transcriber>,
    ) {
        if let Some(recorder) = recorder {
            recorder.set_samples_wanted(false);
        }
        if let Some(in_flight) = self.in_flight.take() {
            in_flight.cancel.store(true, Ordering::SeqCst);
            if let Some(t) = transcriber {
                t.cancel_live();
            }
        }
        self.recorder_attached = false;
        self.recorder_metered = false;
    }

    fn update_wanted(
        &self,
        recorder: Option<&mut VoiceRecorder>,
        transcriber: Option<&Transcriber>,
    ) {
        if let Some(recorder) = recorder {
            recorder.set_samples_wanted(self.samples_wanted(transcriber));
        }
    }

    fn can_hear(&self, transcriber: Option<&Transcriber>) -> bool {
        self.enabled
            && transcriber.is_some_and(Transcriber::live_ready)
            && self.recorder_attached
            && self.recorder_metered
    }

    fn set_status(&mut self, status: LiveStatus) {
        if status == self.status {
            return;
        }
        self.status = status;
        self.events.push_back(LiveEvent::StatusChanged);
    }

    fn start(&mut self, transcriber: Option<&Transcriber>) {
        self.generation += 1;
        self.recording = true;
        self.live = Some(LiveWindows::with_rules(16000, self.rules));
        self.windows = 0;
        self.late = 0;
        self.in_flight = None;
        self.language.clear();
        if let Some(t) = transcriber
            && t.language() != "auto"
        {
            self.language = t.language();
        } else {
            let preferred = known_language(&self.preferred);
            self.language = if preferred == "auto" {
                String::new()
            } else {
                preferred
            };
        }
        self.rate = 0;
        let next = if self.can_hear(transcriber) {
            LiveStatus::Waiting
        } else {
            LiveStatus::Off
        };
        self.set_status(next);
        self.events.push_back(LiveEvent::TextChanged);
    }

    fn end(&mut self, transcriber: Option<&mut Transcriber>) {
        if !self.recording {
            return;
        }
        self.recording = false;
        self.generation += 1;
        if let Some(in_flight) = self.in_flight.take() {
            in_flight.cancel.store(true, Ordering::SeqCst);
            if let Some(t) = transcriber {
                t.cancel_live();
            }
        }
        if self.status != LiveStatus::Slow {
            self.set_status(LiveStatus::Off);
        }
    }

    fn hear_next(&mut self, transcriber: &mut Transcriber) {
        if !self.recording
            || self.in_flight.is_some()
            || self.status == LiveStatus::Slow
            || !self.can_hear(Some(transcriber))
            || transcriber.busy()
            || transcriber.hearing_live()
        {
            return;
        }
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if !live.due() {
            return;
        }
        let window = live.take();
        if window.is_null() {
            return;
        }
        let rate = live.sample_rate();
        let language = if self.language.is_empty() {
            "auto"
        } else {
            &self.language
        };
        let guard = LiveGuard::new();
        let Some(ticket) =
            transcriber.hear_live(window.samples.clone(), rate, language, guard.weak())
        else {
            return;
        };
        self.in_flight = Some(InFlight {
            id: ticket.id,
            generation: self.generation,
            window,
            cancel: ticket.cancel,
            _guard: guard,
        });
        if self.windows == 0 {
            self.set_status(LiveStatus::Hearing);
        }
    }
}
