//! Playback engine, metadata prober, and WAV-only audio decoder (`src/app/media/mediaengine.h`,
//! `mediaengine_none.cpp`, `decodewav.cpp`).
//!
//! The actual audio/video decoding and rendering backends (Qt Multimedia `mediaengine_qt.cpp`,
//! browser `<audio>`/`<video>` `mediaengine_wasm.cpp`, or Tauri WebView playback) implement
//! [`MediaEngine`] and [`MediaProber`]. This module provides those narrow host traits, the
//! no-multimedia fallbacks ([`NoMediaEngine`], [`NoMediaProber`]), the deduplicated FIFO prober
//! queue ([`ProberQueue`]), and [`decode_wav_only`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_media::{SPEECH_SAMPLE_RATE, read_wav, resample, to_mono};

use crate::host::{MediaFs, file_name};

/// Opaque identifier of a video output surface (replaces `QObject *output` in C++).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SurfaceId(pub u64);

/// Intrinsic dimensions of a video stream in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VideoSize {
    pub width: i32,
    pub height: i32,
}

impl VideoSize {
    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }

    pub const fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
}

/// Metadata read from a media file without playing it (`MediaInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub ok: bool,
    pub error: String,
    /// Duration in milliseconds, or `-1` when unknown.
    pub duration_ms: i64,
    pub has_video: bool,
    pub video_size: VideoSize,
    /// Encoded PNG bytes of the video's first frame (at most 960 px wide), if any.
    pub poster_png: Option<Vec<u8>>,
}

impl Default for MediaInfo {
    fn default() -> Self {
        Self {
            ok: false,
            error: String::new(),
            duration_ms: -1,
            has_video: false,
            video_size: VideoSize::default(),
            poster_png: None,
        }
    }
}

/// Signals emitted by a [`MediaEngine`] toward [`crate::playback::MediaPlayback`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineEvent {
    PositionChanged,
    DurationChanged,
    /// `playing()` or `loading()` changed.
    StateChanged,
    HasVideoChanged,
    /// Playback reached the end of the file.
    Ended,
    ErrorChanged,
}

/// Narrow host trait for playing one media file (`MediaEngine`).
pub trait MediaEngine {
    /// Whether this build/device can play media at all.
    fn available(&self) -> bool;
    /// Sets the URL to play (`""` unloads).
    fn set_source(&mut self, url: &str);
    fn play(&mut self);
    fn pause(&mut self);
    fn stop(&mut self);
    /// Seeks to `ms` (remembered if called before the source finishes loading).
    fn set_position(&mut self, ms: i64);
    fn position(&self) -> i64;
    /// Duration in milliseconds, or `-1` until known.
    fn duration(&self) -> i64;
    fn playing(&self) -> bool;
    /// Opening or buffering: nothing to play yet.
    fn loading(&self) -> bool;
    fn has_video(&self) -> bool;
    fn set_rate(&mut self, rate: f64);
    /// Volume in `[0.0, 1.0]`.
    fn set_volume(&mut self, volume: f64);
    fn set_muted(&mut self, muted: bool);
    /// Binds or detaches the video output surface.
    fn set_video_output(&mut self, output: Option<SurfaceId>);
    /// Error message, or `""` when healthy.
    fn error(&self) -> String;
    /// Drains any pending [`EngineEvent`]s produced since the last poll.
    fn take_events(&mut self) -> Vec<EngineEvent>;
}

/// Fallback [`MediaEngine`] when multimedia playback is unavailable (`mediaengine_none.cpp`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoMediaEngine;

impl MediaEngine for NoMediaEngine {
    fn available(&self) -> bool {
        false
    }
    fn set_source(&mut self, _url: &str) {}
    fn play(&mut self) {}
    fn pause(&mut self) {}
    fn stop(&mut self) {}
    fn set_position(&mut self, _ms: i64) {}
    fn position(&self) -> i64 {
        0
    }
    fn duration(&self) -> i64 {
        -1
    }
    fn playing(&self) -> bool {
        false
    }
    fn loading(&self) -> bool {
        false
    }
    fn has_video(&self) -> bool {
        false
    }
    fn set_rate(&mut self, _rate: f64) {}
    fn set_volume(&mut self, _volume: f64) {}
    fn set_muted(&mut self, _muted: bool) {}
    fn set_video_output(&mut self, _output: Option<SurfaceId>) {}
    fn error(&self) -> String {
        "this build of Brulion plays no audio or video".to_owned()
    }
    fn take_events(&mut self) -> Vec<EngineEvent> {
        Vec::new()
    }
}

/// Narrow host trait for probing media files one after another in the background (`MediaProber`).
pub trait MediaProber {
    /// Queues `url` to be probed.
    fn probe(&mut self, url: &str);
    /// Drains completed `(url, MediaInfo)` results.
    fn take_probed(&mut self) -> Vec<(String, MediaInfo)>;
}

/// Fallback [`MediaProber`] when probing is unavailable (`mediaengine_none.cpp`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NoMediaProber;

impl MediaProber for NoMediaProber {
    fn probe(&mut self, _url: &str) {}
    fn take_probed(&mut self) -> Vec<(String, MediaInfo)> {
        Vec::new()
    }
}

/// Deduplicated FIFO queue used by prober implementations (`QtMediaProber`): each URL is probed
/// once at a time in request order; duplicate requests for the current or queued URL are ignored.
#[derive(Debug, Default, Clone)]
pub struct ProberQueue {
    current: Option<String>,
    queue: VecDeque<String>,
}

impl ProberQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueues `url` if it is not already current or waiting. Returns `true` if a new probe can
    /// start immediately (nothing was in flight).
    pub fn enqueue(&mut self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        if self.current.as_deref() == Some(url) || self.queue.iter().any(|queued| queued == url) {
            return false;
        }
        self.queue.push_back(url.to_owned());
        self.current.is_none() && self.queue.len() == 1
    }

    /// Starts the next waiting URL if nothing is currently being probed.
    pub fn take_next(&mut self) -> Option<&str> {
        if self.current.is_none() {
            self.current = self.queue.pop_front();
        }
        self.current.as_deref()
    }

    /// Completes and returns the currently active URL.
    pub fn finish_current(&mut self) -> Option<String> {
        self.current.take()
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.current.is_none() && self.queue.is_empty()
    }

    pub fn pending_len(&self) -> usize {
        self.queue.len()
    }
}

/// Decodes raw WAV bytes into 16 kHz mono float samples for speech recognition (`decodewav.cpp`).
pub fn decode_wav_bytes(bytes: &[u8], cancel: Option<&AtomicBool>) -> Result<Vec<f32>, String> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("stopped".to_owned());
    }
    let pcm = read_wav(bytes)
        .map_err(|why| format!("this build of Brulion decodes only WAV recordings ({why})"))?;
    Ok(resample(
        &to_mono(&pcm.samples, pcm.channels),
        pcm.sample_rate,
        SPEECH_SAMPLE_RATE,
    ))
}

/// Decodes a WAV file at `path` through `fs` into 16 kHz mono float samples (`decodeWavOnly()`).
pub fn decode_wav_only(
    path: &str,
    fs: &dyn MediaFs,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<f32>, String> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("stopped".to_owned());
    }
    let bytes = fs
        .read_file(path)
        .map_err(|_| format!("cannot read {}", file_name(path)))?;
    decode_wav_bytes(&bytes, cancel)
}
