// The browser's own players and microphone for audio and video in notes (docs/UI.md "Audio and
// video" → In the browser; the app's mediaengine_wasm.cpp and voicerecorder_wasm.cpp): an HTML
// <audio> / <video> element of the page playing a file's bytes from a blob URL — a video's element
// laid over the app's canvas where the player is — and MediaRecorder over getUserMedia's
// microphone. Nothing calls back into C++: the app reads their state a few times a second
// (htmlmedia.h tells what changed). Include as "wasm/wasmmedia.h".
#pragma once

#include <QByteArray>
#include <QString>

namespace brulion::platform::wasm {

/// One media element of the page (made hidden; a video's shown with place()).
class MediaElement {
public:
    explicit MediaElement(bool video);
    ~MediaElement();
    MediaElement(const MediaElement &) = delete;
    MediaElement &operator=(const MediaElement &) = delete;

    /// Plays `bytes` (of type `mime`) from now on; the previous blob URL is revoked. Empty: none.
    void load(const QByteArray &bytes, const QString &mime);
    void play();
    void pause();
    void seek(double seconds);
    void setRate(double rate);
    void setVolume(double volume, bool muted);
    /// currentTime, duration (NaN unknown), paused, ended, readyState, error code, videoWidth,
    /// videoHeight — htmlmedia.h's HtmlMediaState, in this order.
    void read(double out[8]) const;
    /// The element over the canvas at x, y, w × h (CSS px from the app's screen's top left), or
    /// hidden.
    void place(double x, double y, double w, double h, bool shown);

private:
    int m_id;
};

/// The microphone recorded with MediaRecorder (one at a time).
class MicRecorder {
public:
    enum class State { Asking, Ready, Recording, Paused, Denied, Failed, Finishing, Done };
    MicRecorder();
    ~MicRecorder();
    MicRecorder(const MicRecorder &) = delete;
    MicRecorder &operator=(const MicRecorder &) = delete;

    /// MediaRecorder records into `mime` here (MediaRecorder.isTypeSupported).
    static bool supports(const QString &mime);
    /// Asks for the microphone (the browser asks the user): Ready once given, ready to record into
    /// `mime`; Denied or Failed.
    void start(const QString &mime);
    /// Ready: records from now on.
    void record();
    void pause();
    void resume();
    /// Ends it: Finishing, then Done once the last bytes came (take()).
    void finish();
    /// Ends it at once, the bytes dropped.
    void abort();
    State state() const;
    /// Why it failed ("" none).
    QString error() const;
    /// The microphone's level now, 0–1 (an AnalyserNode's peak).
    double level() const;
    /// Done: the recording's bytes (once).
    QByteArray take();

private:
    int m_id;
};

} // namespace brulion::platform::wasm
