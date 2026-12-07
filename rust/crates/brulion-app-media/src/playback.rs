//! The app's single audio and video player (`src/app/media/mediaplayback.h`,
//! `mediaplayback.cpp`).
//!
//! Only one file plays at a time: starting another pauses the previous one and remembers where it
//! left off ([`MediaPlayback::position_of`]). Time fragments (`#t=10,20`) start playback at the
//! fragment's start and pause it at the fragment's end. A sound keeps playing when no view shows
//! it (the now-playing bar takes over when [`MediaPlayback::views`] is `0`); a video plays only
//! while at least one surface is attached to it.
//!
//! The underlying [`MediaEngine`] and [`MediaProber`] are created lazily on first use so app
//! startup pays nothing until media is played or probed. Signals become [`PlaybackEvent`]s drained
//! via [`MediaPlayback::take_events`].

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::rc::Rc;

use brulion_media::{TimeRange, format_time, time_fragment};
use brulion_qt::geom::fuzzy_compare;
use sha1::{Digest, Sha1};

use crate::engine::{
    EngineEvent, MediaEngine, MediaInfo, MediaProber, NoMediaEngine, NoMediaProber, SurfaceId,
};
use crate::host::{MediaFs, file_name, local_file_url, parent_dir};

/// The playback speeds offered by [`MediaPlayback::cycle_rate`].
pub const RATES: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];

/// Factory creating the playback engine on first use.
pub type EngineFactory = Box<dyn FnMut() -> Box<dyn MediaEngine>>;
/// Factory creating the metadata prober on first use.
pub type ProberFactory = Box<dyn FnMut() -> Box<dyn MediaProber>>;

/// State of [`MediaPlayback::info`] for a media path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaInfoState {
    #[default]
    Unknown,
    Loading,
    Ready,
    Failed,
}

impl MediaInfoState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Loading => "loading",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

/// Typed snapshot returned by [`MediaPlayback::info`] (replaces C++'s `QVariantMap`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfoView {
    pub state: MediaInfoState,
    pub duration_ms: i64,
    pub has_video: bool,
    pub poster: String,
    pub width: i32,
    pub height: i32,
    pub error: String,
}

impl Default for MediaInfoView {
    fn default() -> Self {
        Self {
            state: MediaInfoState::Unknown,
            duration_ms: -1,
            has_video: false,
            poster: String::new(),
            width: 0,
            height: 0,
            error: String::new(),
        }
    }
}

/// Signals emitted by [`MediaPlayback`] (drained with [`MediaPlayback::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackEvent {
    AvailableChanged,
    SourceChanged,
    StateChanged,
    PositionChanged,
    DurationChanged,
    HasVideoChanged,
    RateChanged,
    VolumeChanged,
    ErrorChanged,
    ViewsChanged,
    InfoChanged(String),
    /// The loaded file reached its end (or its time fragment's end).
    Ended(String),
}

struct Surface {
    output: SurfaceId,
    path: String,
}

struct InfoEntry {
    state: MediaInfoState,
    media: MediaInfo,
    poster: String,
    url: String,
}

/// The app's single audio and video player controller (`brulion::media::MediaPlayback`).
pub struct MediaPlayback {
    media_supported: bool,
    engine_factory: EngineFactory,
    prober_factory: ProberFactory,
    engine: Option<Box<dyn MediaEngine>>,
    prober: Option<Box<dyn MediaProber>>,
    fs: Rc<dyn MediaFs>,
    path: String,
    url: String,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
    at_end: bool,
    rate: f64,
    volume: f64,
    muted: bool,
    views: usize,
    view_counts: HashMap<String, usize>,
    surfaces: Vec<Surface>,
    video_output: Option<SurfaceId>,
    positions: HashMap<String, i64>,
    info: HashMap<String, InfoEntry>,
    probing: HashMap<String, String>,
    info_revision: u64,
    poster_folder: String,
    events: VecDeque<PlaybackEvent>,
}

impl fmt::Debug for MediaPlayback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaPlayback")
            .field("available", &self.available())
            .field("engine_made", &self.engine_made())
            .field("path", &self.path)
            .field("rate", &self.rate)
            .field("volume", &self.volume)
            .field("muted", &self.muted)
            .field("views", &self.views)
            .finish_non_exhaustive()
    }
}

impl Drop for MediaPlayback {
    fn drop(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.set_video_output(None);
        }
    }
}

impl MediaPlayback {
    /// Creates a player whose engine and prober are constructed lazily on first use.
    pub fn new(
        media_supported: bool,
        engine_factory: EngineFactory,
        prober_factory: ProberFactory,
        fs: Rc<dyn MediaFs>,
    ) -> Self {
        Self {
            media_supported,
            engine_factory,
            prober_factory,
            engine: None,
            prober: None,
            fs,
            path: String::new(),
            url: String::new(),
            start_ms: None,
            end_ms: None,
            at_end: false,
            rate: 1.0,
            volume: 1.0,
            muted: false,
            views: 0,
            view_counts: HashMap::new(),
            surfaces: Vec::new(),
            video_output: None,
            positions: HashMap::new(),
            info: HashMap::new(),
            probing: HashMap::new(),
            info_revision: 0,
            poster_folder: String::new(),
            events: VecDeque::new(),
        }
    }

    /// Creates a player with pre-built engine and prober instances (used in tests).
    pub fn with_backends(
        engine: Box<dyn MediaEngine>,
        prober: Box<dyn MediaProber>,
        fs: Rc<dyn MediaFs>,
    ) -> Self {
        let supported = engine.available();
        let mut player = Self::new(
            supported,
            Box::new(|| Box::new(NoMediaEngine)),
            Box::new(|| Box::new(NoMediaProber)),
            fs,
        );
        player.engine = Some(engine);
        player.prober = Some(prober);
        player
    }

    /// Drains all queued [`PlaybackEvent`]s in emission order.
    pub fn take_events(&mut self) -> Vec<PlaybackEvent> {
        self.events.drain(..).collect()
    }

    /// Whether this build/system can play audio and video.
    pub fn available(&self) -> bool {
        self.engine
            .as_deref()
            .map_or(self.media_supported, MediaEngine::available)
    }

    /// Whether the engine or prober has been created yet.
    pub fn engine_made(&self) -> bool {
        self.engine.is_some() || self.prober.is_some()
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// File name of the loaded path, for the now-playing bar.
    pub fn title(&self) -> &str {
        file_name(&self.path)
    }

    pub fn playing(&self) -> bool {
        !self.path.is_empty() && self.engine.as_deref().is_some_and(MediaEngine::playing)
    }

    pub fn loading(&self) -> bool {
        !self.path.is_empty() && self.engine.as_deref().is_some_and(MediaEngine::loading)
    }

    pub fn position(&self) -> i64 {
        if self.path.is_empty() {
            return 0;
        }
        self.engine.as_deref().map_or(0, MediaEngine::position)
    }

    pub fn duration(&self) -> i64 {
        if self.path.is_empty() {
            return -1;
        }
        if let Some(engine) = self.engine.as_deref() {
            let d = engine.duration();
            if d > 0 {
                return d;
            }
        }
        self.info
            .get(&self.path)
            .filter(|entry| entry.media.duration_ms > 0)
            .map_or(-1, |entry| entry.media.duration_ms)
    }

    pub fn has_video(&self) -> bool {
        !self.path.is_empty() && self.engine.as_deref().is_some_and(MediaEngine::has_video)
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn set_rate(&mut self, rate: f64) {
        let rate = rate.clamp(0.25, 4.0);
        if fuzzy_compare(rate, self.rate) {
            return;
        }
        self.rate = rate;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_rate(rate);
        }
        self.events.push_back(PlaybackEvent::RateChanged);
    }

    pub fn volume(&self) -> f64 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f64) {
        let volume = volume.clamp(0.0, 1.0);
        if fuzzy_compare(volume + 1.0, self.volume + 1.0) {
            return;
        }
        self.volume = volume;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_volume(volume);
        }
        if self.muted && volume > 0.0 {
            self.muted = false;
            if let Some(engine) = self.engine.as_mut() {
                engine.set_muted(false);
            }
        }
        self.events.push_back(PlaybackEvent::VolumeChanged);
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        if muted == self.muted {
            return;
        }
        self.muted = muted;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_muted(muted);
        }
        self.events.push_back(PlaybackEvent::VolumeChanged);
    }

    pub fn error(&self) -> String {
        if self.path.is_empty() {
            return String::new();
        }
        self.engine
            .as_deref()
            .map_or_else(String::new, MediaEngine::error)
    }

    pub fn views(&self) -> usize {
        self.views
    }

    pub fn info_revision(&self) -> u64 {
        self.info_revision
    }

    /// The time fragment's end in milliseconds, or `-1` when none.
    pub fn end_position(&self) -> i64 {
        self.end_ms.unwrap_or(-1)
    }

    /// Sets the folder where video posters are cached (`""` disables disk poster caching).
    pub fn set_poster_folder(&mut self, folder: impl Into<String>) {
        self.poster_folder = folder.into();
    }

    pub fn poster_folder(&self) -> &str {
        &self.poster_folder
    }

    pub fn engine_ref(&self) -> Option<&dyn MediaEngine> {
        self.engine.as_deref()
    }

    pub fn engine_mut(&mut self) -> Option<&mut (dyn MediaEngine + 'static)> {
        self.engine.as_deref_mut()
    }

    pub fn prober_ref(&self) -> Option<&dyn MediaProber> {
        self.prober.as_deref()
    }

    pub fn prober_mut(&mut self) -> Option<&mut (dyn MediaProber + 'static)> {
        self.prober.as_deref_mut()
    }

    fn ensure_engine(&mut self) -> bool {
        if self.engine.is_none() {
            let mut engine = (self.engine_factory)();
            engine.set_rate(self.rate);
            engine.set_volume(self.volume);
            engine.set_muted(self.muted);
            let avail = engine.available();
            self.engine = Some(engine);
            if !avail {
                self.events.push_back(PlaybackEvent::AvailableChanged);
            }
        }
        self.engine.as_deref().is_some_and(MediaEngine::available)
    }

    fn ensure_prober(&mut self) {
        if self.prober.is_none() {
            self.prober = Some((self.prober_factory)());
        }
    }

    fn remember(&mut self) {
        if self.path.is_empty() {
            return;
        }
        let Some(engine) = self.engine.as_deref() else {
            return;
        };
        let at = engine.position();
        let total = engine.duration();
        // Played to (almost) the end: from the start next time.
        if self.at_end || at <= 0 || (total > 0 && at >= total - 500) {
            self.positions.remove(&self.path);
        } else {
            self.positions.insert(self.path.clone(), at);
        }
    }

    fn load(&mut self, path: &str, url: &str) {
        self.remember();
        self.ensure_engine();
        if let Some(engine) = self.engine.as_mut() {
            engine.pause();
        }
        self.poll_engine();
        self.path = path.to_owned();
        self.url = url.to_owned();
        self.at_end = false;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_source(url);
            engine.set_rate(self.rate);
            engine.set_volume(self.volume);
            engine.set_muted(self.muted);
        }
        self.poll_engine();
        self.update_video_output();
        let views = self.view_counts.get(path).copied().unwrap_or(0);
        if views != self.views {
            self.views = views;
            self.events.push_back(PlaybackEvent::ViewsChanged);
        }
        self.events.push_back(PlaybackEvent::SourceChanged);
        self.events.push_back(PlaybackEvent::DurationChanged);
        self.events.push_back(PlaybackEvent::PositionChanged);
        self.events.push_back(PlaybackEvent::HasVideoChanged);
        self.events.push_back(PlaybackEvent::StateChanged);
        self.events.push_back(PlaybackEvent::ErrorChanged);
    }

    /// Plays `path` (`url`), optionally bounded to a `#t=` time fragment (`start_ms`, `end_ms`).
    pub fn play(&mut self, path: &str, url: &str, start_ms: Option<i64>, end_ms: Option<i64>) {
        if path.is_empty() || !self.available() || !self.ensure_engine() {
            return;
        }
        let start = start_ms.filter(|&s| s >= 0);
        let end = end_ms.filter(|&e| e >= 0 && start.is_none_or(|s| e > s));
        if path != self.path || url != self.url {
            let left = self.positions.get(path).copied().unwrap_or(0);
            self.load(path, url);
            self.start_ms = start;
            self.end_ms = end;
            self.events.push_back(PlaybackEvent::SourceChanged);
            if let Some(engine) = self.engine.as_mut() {
                engine.set_position(start.unwrap_or(left));
            }
            self.poll_engine();
        } else if start != self.start_ms || end != self.end_ms {
            self.start_ms = start;
            self.end_ms = end;
            self.events.push_back(PlaybackEvent::SourceChanged);
            if let Some(s) = start {
                if let Some(engine) = self.engine.as_mut() {
                    engine.set_position(s);
                }
                self.poll_engine();
            }
            self.at_end = false;
        } else if self.at_end {
            let from = self.start_ms.unwrap_or(0).max(0);
            if let Some(engine) = self.engine.as_mut() {
                engine.set_position(from);
            }
            self.poll_engine();
            self.at_end = false;
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.play();
        }
        self.poll_engine();
    }

    /// Plays `path` from `ms` unconditionally without any fragment end boundary (clicking a
    /// transcript's moment link).
    pub fn play_at(&mut self, path: &str, url: &str, ms: i64) {
        if path.is_empty() || !self.available() || !self.ensure_engine() {
            return;
        }
        if path != self.path || url != self.url {
            self.load(path, url);
            self.start_ms = None;
            self.end_ms = None;
            self.events.push_back(PlaybackEvent::SourceChanged);
        } else if self.start_ms.is_some() || self.end_ms.is_some() {
            self.start_ms = None;
            self.end_ms = None;
            self.events.push_back(PlaybackEvent::SourceChanged);
        }
        self.at_end = false;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_position(ms.max(0));
        }
        self.poll_engine();
        if let Some(engine) = self.engine.as_mut() {
            engine.play();
        }
        self.poll_engine();
    }

    /// Pauses when currently playing `path`, otherwise calls [`MediaPlayback::play`].
    pub fn toggle(&mut self, path: &str, url: &str, start_ms: Option<i64>, end_ms: Option<i64>) {
        if path == self.path && self.playing() {
            self.pause();
        } else {
            self.play(path, url, start_ms, end_ms);
        }
    }

    pub fn pause(&mut self) {
        if let Some(engine) = self.engine.as_mut() {
            engine.pause();
        } else {
            return;
        }
        self.poll_engine();
        self.remember();
    }

    /// Unloads the current file while remembering where it left off.
    pub fn stop(&mut self) {
        if self.path.is_empty() || self.engine.is_none() {
            return;
        }
        self.remember();
        if let Some(engine) = self.engine.as_mut() {
            engine.stop();
        }
        self.poll_engine();
        self.path.clear();
        self.update_video_output();
        if let Some(engine) = self.engine.as_mut() {
            engine.set_source("");
        }
        self.poll_engine();
        self.url.clear();
        self.start_ms = None;
        self.end_ms = None;
        self.at_end = false;
        if self.views != 0 {
            self.views = 0;
            self.events.push_back(PlaybackEvent::ViewsChanged);
        }
        self.events.push_back(PlaybackEvent::SourceChanged);
        self.events.push_back(PlaybackEvent::StateChanged);
        self.events.push_back(PlaybackEvent::PositionChanged);
        self.events.push_back(PlaybackEvent::DurationChanged);
        self.events.push_back(PlaybackEvent::HasVideoChanged);
        self.events.push_back(PlaybackEvent::ErrorChanged);
    }

    /// Seeks the loaded file to `ms`, clamping to `[0, duration]` when duration is known.
    pub fn seek(&mut self, ms: i64) {
        if self.path.is_empty() || self.engine.is_none() {
            return;
        }
        let mut at = ms.max(0);
        if let Some(engine) = self.engine.as_deref() {
            let dur = engine.duration();
            if dur > 0 {
                at = at.min(dur);
            }
        }
        self.at_end = false;
        // A seek past the fragment's end lets the file play on.
        if self.end_ms.is_some_and(|end| at >= end) {
            self.end_ms = None;
            self.events.push_back(PlaybackEvent::SourceChanged);
        }
        if let Some(engine) = self.engine.as_mut() {
            engine.set_position(at);
        }
        self.poll_engine();
        self.events.push_back(PlaybackEvent::PositionChanged);
    }

    /// Moves forward or backward by `delta_ms`.
    pub fn skip(&mut self, delta_ms: i64) {
        self.seek(self.position().saturating_add(delta_ms));
    }

    /// Advances to the next speed in [`RATES`], wrapping back to the first after the last.
    pub fn cycle_rate(&mut self) {
        for &r in &RATES {
            if r > self.rate + 0.01 {
                self.set_rate(r);
                return;
            }
        }
        self.set_rate(RATES[0]);
    }

    pub fn rates() -> &'static [f64] {
        &RATES
    }

    /// Formats a playback rate as `"1×"`, `"1.25×"`, `"1.5×"`.
    pub fn rate_text(rate: f64) -> String {
        format!("{}×", brulion_qt::number_g(rate, 3))
    }

    /// Remembered position for `path` (`0` if never played or played to the end; current position
    /// if `path` is currently loaded).
    pub fn position_of(&self, path: &str) -> i64 {
        if path == self.path && !self.path.is_empty() {
            return self.position();
        }
        self.positions.get(path).copied().unwrap_or(0)
    }

    /// Formats a playback time (`"1:23"` or `"0:01:23"`).
    pub fn time_text(ms: i64, total_ms: i64) -> String {
        format_time(ms, total_ms)
    }

    /// Builds a wiki link to the whole-second moment `ms` of `target`: `"[[Nagranie.m4a#t=83]]"`,
    /// or `"[[a.ogg]]"` when under one second.
    pub fn moment_link(target: &str, ms: i64) -> String {
        let at = ms / 1000 * 1000;
        let fragment = if at > 0 {
            time_fragment(&TimeRange {
                start_ms: Some(at),
                end_ms: None,
            })
        } else {
            String::new()
        };
        if fragment.is_empty() {
            format!("[[{target}]]")
        } else {
            format!("[[{target}#{fragment}]]")
        }
    }

    /// Registers a visible view showing `path` (embed tile or media view).
    pub fn add_view(&mut self, path: &str) {
        if path.is_empty() {
            return;
        }
        let count = self.view_counts.entry(path.to_owned()).or_insert(0);
        *count += 1;
        let count = *count;
        if path == self.path {
            self.views = count;
            self.events.push_back(PlaybackEvent::ViewsChanged);
        }
    }

    /// Unregisters a view showing `path`.
    pub fn remove_view(&mut self, path: &str) {
        let Some(count) = self.view_counts.get_mut(path) else {
            return;
        };
        *count = count.saturating_sub(1);
        let remaining = *count;
        if remaining == 0 {
            self.view_counts.remove(path);
        }
        if path == self.path {
            self.views = remaining;
            self.events.push_back(PlaybackEvent::ViewsChanged);
        }
    }

    fn update_video_output(&mut self) {
        let top = if self.path.is_empty() {
            None
        } else {
            self.surfaces
                .iter()
                .rev()
                .find(|s| s.path == self.path)
                .map(|s| s.output)
        };
        if top == self.video_output {
            return;
        }
        self.video_output = top;
        if let Some(engine) = self.engine.as_mut() {
            engine.set_video_output(top);
        }
    }

    /// Attaches a video surface for `path`. The most recently attached surface for the loaded file
    /// wins; detaching it hands the picture back to the previous one.
    pub fn attach_video(&mut self, path: &str, output: SurfaceId) {
        self.surfaces.retain(|s| s.output != output);
        self.surfaces.push(Surface {
            output,
            path: path.to_owned(),
        });
        self.update_video_output();
    }

    /// Detaches a video surface. When the last surface of a playing video goes away, playback
    /// pauses automatically (audio keeps playing unseen).
    pub fn detach_video(&mut self, output: SurfaceId) {
        let before = self.surfaces.len();
        self.surfaces.retain(|s| s.output != output);
        if self.surfaces.len() == before && self.video_output != Some(output) {
            return;
        }
        self.update_video_output();
        if self.video_output.is_none()
            && !self.path.is_empty()
            && self
                .engine
                .as_deref()
                .is_some_and(|e| e.has_video() && e.playing())
        {
            self.pause();
        }
    }

    /// Returns cached metadata for `path`, kicking off a background probe on first request (or
    /// when `url` changed).
    pub fn info(&mut self, path: &str, url: &str) -> MediaInfoView {
        if path.is_empty() {
            return MediaInfoView::default();
        }
        let needs_probe = match self.info.get(path) {
            None => true,
            Some(entry) => entry.url != url && !url.is_empty(),
        };
        if needs_probe {
            if !self.available() || url.is_empty() {
                return MediaInfoView::default();
            }
            let poster = self
                .poster_path(path, url)
                .filter(|cached| self.fs.exists(cached))
                .map(|cached| local_file_url(&cached))
                .unwrap_or_default();
            self.info.insert(
                path.to_owned(),
                InfoEntry {
                    state: MediaInfoState::Loading,
                    media: MediaInfo::default(),
                    poster,
                    url: url.to_owned(),
                },
            );
            self.probing.insert(url.to_owned(), path.to_owned());
            self.ensure_prober();
            if let Some(prober) = self.prober.as_mut() {
                prober.probe(url);
            }
        }
        let Some(entry) = self.info.get(path) else {
            return MediaInfoView::default();
        };
        MediaInfoView {
            state: entry.state,
            duration_ms: entry.media.duration_ms,
            has_video: entry.media.has_video,
            poster: entry.poster.clone(),
            width: entry.media.video_size.width,
            height: entry.media.video_size.height,
            error: entry.media.error.clone(),
        }
    }

    /// Drops cached metadata for `path` so the next [`MediaPlayback::info`] call probes again.
    pub fn forget(&mut self, path: &str) {
        if self.info.remove(path).is_some() {
            self.info_revision += 1;
            self.events
                .push_back(PlaybackEvent::InfoChanged(path.to_owned()));
        }
    }

    /// Computes the deterministic SHA-1 cache path for the poster of `(path, url)` based on its
    /// vault path, file size, and modification timestamp.
    pub fn poster_path(&self, path: &str, url: &str) -> Option<String> {
        if self.poster_folder.is_empty() || url.is_empty() {
            return None;
        }
        let parsed = brulion_qurl::Url::new(url);
        if !parsed.is_local_file() {
            return None;
        }
        let local = parsed.to_local_file();
        let stat = self.fs.file_stat(&local)?;
        let key = format!("{path}\n{}\n{}", stat.size, stat.modified_ms);
        let hex = brulion_qt::to_hex(&Sha1::digest(key.as_bytes()));
        Some(format!("{}/{hex}.png", self.poster_folder))
    }

    /// Drains any pending events from the underlying [`MediaEngine`] and processes them.
    pub fn poll_engine(&mut self) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        let events = engine.take_events();
        for event in events {
            self.on_engine_event(event);
        }
    }

    /// Processes a single event reported by the [`MediaEngine`].
    pub fn on_engine_event(&mut self, event: EngineEvent) {
        match event {
            EngineEvent::PositionChanged => self.on_position(),
            EngineEvent::DurationChanged => {
                self.events.push_back(PlaybackEvent::DurationChanged);
            }
            EngineEvent::HasVideoChanged => {
                self.events.push_back(PlaybackEvent::HasVideoChanged);
            }
            EngineEvent::StateChanged => {
                self.events.push_back(PlaybackEvent::StateChanged);
            }
            EngineEvent::ErrorChanged => {
                self.events.push_back(PlaybackEvent::ErrorChanged);
            }
            EngineEvent::Ended => {
                self.at_end = true;
                self.positions.remove(&self.path);
                self.events
                    .push_back(PlaybackEvent::Ended(self.path.clone()));
            }
        }
    }

    fn on_position(&mut self) {
        let reached_end = self.end_ms.is_some_and(|end| {
            self.engine
                .as_deref()
                .is_some_and(|e| e.playing() && e.position() >= end)
        });
        if reached_end && let Some(end) = self.end_ms {
            if let Some(engine) = self.engine.as_mut() {
                engine.pause();
                engine.set_position(end);
            }
            self.at_end = true;
            self.events
                .push_back(PlaybackEvent::Ended(self.path.clone()));
            self.poll_engine();
        }
        self.events.push_back(PlaybackEvent::PositionChanged);
    }

    /// Drains any completed probe answers from the underlying [`MediaProber`].
    pub fn poll_prober(&mut self) {
        let Some(prober) = self.prober.as_mut() else {
            return;
        };
        let answers = prober.take_probed();
        for (url, media) in answers {
            self.on_probed(&url, media);
        }
    }

    /// Applies one completed probe result for `url`.
    pub fn on_probed(&mut self, url: &str, media: MediaInfo) {
        let Some(path) = self.probing.remove(url) else {
            return;
        };
        if path.is_empty() || self.info.get(&path).is_none_or(|e| e.url != url) {
            return;
        }
        let mut saved_poster = None;
        if let Some(png) = &media.poster_png
            && !png.is_empty()
            && let Some(file) = self.poster_path(&path, url)
            && self.fs.create_dir_all(parent_dir(&file)).is_ok()
            && self.fs.write_file(&file, png).is_ok()
        {
            self.info_revision += 1;
            saved_poster = Some(format!(
                "{}?r={}",
                local_file_url(&file),
                self.info_revision
            ));
        }
        if let Some(entry) = self.info.get_mut(&path) {
            entry.state = if media.ok {
                MediaInfoState::Ready
            } else {
                MediaInfoState::Failed
            };
            entry.media = media;
            if let Some(poster) = saved_poster {
                entry.poster = poster;
            }
        }
        self.info_revision += 1;
        if path == self.path {
            self.events.push_back(PlaybackEvent::DurationChanged);
        }
        self.events.push_back(PlaybackEvent::InfoChanged(path));
    }
}
