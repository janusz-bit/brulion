// The browser's players and recorder, the part that is no DOM (docs/UI.md "Audio and video" → In
// the browser): mediaengine_wasm.cpp reads an HTML media element's state (platform's
// wasm/wasmmedia.h) a few times a second and tells MediaPlayback what changed, as QMediaPlayer's
// signals do elsewhere; voicerecorder_wasm.cpp records with MediaRecorder in the type picked here.
// Pure, in every build (tests/app/media/tst_media_html.cpp).
#pragma once

#include <QString>
#include <QStringList>

#include <functional>
#include <limits>

namespace brulion::media {

/// What an HTML media element says of itself (its properties of the same names; `error` is its
/// MediaError's code, 0 none).
struct HtmlMediaState {
    double currentTime = 0;
    double duration = std::numeric_limits<double>::quiet_NaN();
    bool paused = true;
    bool ended = false;
    int readyState = 0;
    int error = 0;
    int videoWidth = 0;
    int videoHeight = 0;
};

qint64 positionMs(const HtmlMediaState &s);
/// -1 while unknown (NaN) or endless (a stream).
qint64 durationMs(const HtmlMediaState &s);
/// A file is set and nothing can play yet (readyState under HAVE_CURRENT_DATA), and no error.
bool isLoading(const HtmlMediaState &s, bool hasSource);
bool isPlaying(const HtmlMediaState &s);
bool hasPicture(const HtmlMediaState &s);
/// Why it does not play, in words ("" for 0).
QString errorText(int code);

/// What changed between two reads: the engine's signals to send.
struct HtmlMediaChanges {
    bool position = false;
    bool duration = false;
    bool state = false; ///< playing or loading (or the end, or an error)
    bool picture = false;
    bool ended = false; ///< it got to its end now
    bool error = false;
    friend bool operator==(const HtmlMediaChanges &, const HtmlMediaChanges &) = default;
};
HtmlMediaChanges changesBetween(const HtmlMediaState &before, const HtmlMediaState &now);

/// The type of a media file by its extension, for the blob the element plays.
QString mediaMimeType(const QString &fileName);

/// What MediaRecorder records into: the first of MP4 (Safari: an .m4a, as Android's recordings),
/// WebM with Opus (Chrome, Edge), Ogg with Opus (Firefox) the browser takes; none: empty.
struct RecordingType {
    QString mime;
    QString extension;
};
RecordingType recordingTypeOf(const std::function<bool(const QString &mime)> &supported);

} // namespace brulion::media
