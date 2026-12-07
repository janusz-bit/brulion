//! Pure HTML media element state and MIME/recording-type helpers (`src/app/media/htmlmedia.h`,
//! `htmlmedia.cpp`).
//!
//! Reads an HTML `<audio>` / `<video>` element's snapshot into the media engine's state, computes
//! what changed between two polls, maps file extensions to MIME types for playback blobs, and picks
//! the preferred container/codec pair supported by `MediaRecorder`.

/// Snapshot of an HTML media element's properties (`error` is its `MediaError` code; `0` means
/// no error).
#[derive(Debug, Clone, Copy)]
pub struct HtmlMediaState {
    pub current_time: f64,
    pub duration: f64,
    pub paused: bool,
    pub ended: bool,
    pub ready_state: i32,
    pub error: i32,
    pub video_width: i32,
    pub video_height: i32,
}

impl Default for HtmlMediaState {
    fn default() -> Self {
        Self {
            current_time: 0.0,
            duration: f64::NAN,
            paused: true,
            ended: false,
            ready_state: 0,
            error: 0,
            video_width: 0,
            video_height: 0,
        }
    }
}

const HAVE_CURRENT_DATA: i32 = 2;

fn to_ms(seconds: f64) -> i64 {
    (seconds * 1000.0).round() as i64
}

/// Current playback position in milliseconds.
pub fn position_ms(s: &HtmlMediaState) -> i64 {
    to_ms(s.current_time)
}

/// Media duration in milliseconds, or `-1` while unknown (`NaN`) or endless (an infinite stream).
pub fn duration_ms(s: &HtmlMediaState) -> i64 {
    if s.duration.is_finite() {
        to_ms(s.duration)
    } else {
        -1
    }
}

/// A source is set, no error occurred, and the element has not reached `HAVE_CURRENT_DATA` yet.
pub fn is_loading(s: &HtmlMediaState, has_source: bool) -> bool {
    has_source && s.error == 0 && s.ready_state < HAVE_CURRENT_DATA
}

/// Playing right now (not paused and not at its end).
pub fn is_playing(s: &HtmlMediaState) -> bool {
    !s.paused && !s.ended
}

/// Has a video picture (both intrinsic dimensions positive).
pub fn has_picture(s: &HtmlMediaState) -> bool {
    s.video_width > 0 && s.video_height > 0
}

/// Human-readable description of an HTML `MediaError` code (`""` for `0`).
pub fn error_text(code: i32) -> &'static str {
    match code {
        0 => "",
        1 => "its loading was stopped",
        2 => "it could not be read",
        3 => "the browser could not decode it",
        4 => "the browser plays no file of this format",
        _ => "the browser cannot play it",
    }
}

/// What changed between two polls of an HTML media element: which engine events to emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HtmlMediaChanges {
    pub position: bool,
    pub duration: bool,
    /// Playing or loading (or reached the end, or errored).
    pub state: bool,
    pub picture: bool,
    /// Newly reached its end on this poll.
    pub ended: bool,
    pub error: bool,
}

/// Computes the changes between `before` and `now`.
pub fn changes_between(before: &HtmlMediaState, now: &HtmlMediaState) -> HtmlMediaChanges {
    let position = position_ms(before) != position_ms(now);
    let duration = duration_ms(before) != duration_ms(now);
    let ended = now.ended && !before.ended;
    let error = now.error != before.error;
    let picture = has_picture(before) != has_picture(now);
    let state = before.paused != now.paused
        || before.ended != now.ended
        || error
        || (before.ready_state < HAVE_CURRENT_DATA) != (now.ready_state < HAVE_CURRENT_DATA);
    HtmlMediaChanges {
        position,
        duration,
        state,
        picture,
        ended,
        error,
    }
}

fn suffix_lower(file_name: &str) -> String {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    if base == "." || base == ".." {
        return String::new();
    }
    match base.rfind('.') {
        Some(dot) => brulion_util::unicode::to_lower(&base[dot + 1..]),
        None => String::new(),
    }
}

/// MIME type of a media file by its extension, for the blob an HTML media element plays.
pub fn media_mime_type(file_name: &str) -> &'static str {
    match suffix_lower(file_name).as_str() {
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "weba" => "audio/webm",
        "webm" => "video/webm",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "ogv" => "video/ogg",
        _ => "application/octet-stream",
    }
}

/// MIME type and file extension chosen for `MediaRecorder` in the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecordingType {
    pub mime: &'static str,
    pub extension: &'static str,
}

impl RecordingType {
    pub fn is_empty(&self) -> bool {
        self.mime.is_empty() && self.extension.is_empty()
    }
}

/// Picks the first recording container/codec pair the browser supports:
/// MP4 (`.m4a`, Safari), WebM with Opus (`.webm`, Chrome/Edge), Ogg with Opus (`.ogg`, Firefox).
/// Returns an empty [`RecordingType`] when none is supported.
pub fn recording_type_of(mut supported: impl FnMut(&str) -> bool) -> RecordingType {
    const KINDS: [RecordingType; 3] = [
        RecordingType {
            mime: "audio/mp4",
            extension: "m4a",
        },
        RecordingType {
            mime: "audio/webm;codecs=opus",
            extension: "webm",
        },
        RecordingType {
            mime: "audio/ogg;codecs=opus",
            extension: "ogg",
        },
    ];
    for kind in KINDS {
        if supported(kind.mime) {
            return kind;
        }
    }
    RecordingType::default()
}
