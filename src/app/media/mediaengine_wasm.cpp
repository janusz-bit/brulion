// MediaEngine, MediaProber and decodeAudio() in the browser (docs/UI.md "Audio and video" → In the
// browser): the page's own <audio> / <video> element (platform's wasm/wasmmedia.h) playing the
// file's bytes, its state read ten times a second and told as QMediaPlayer's signals are elsewhere
// (htmlmedia.h). A video's element lies over the canvas in its surface's rectangle
// (qml/media/wasm/MediaVideoSurface.qml hands the engine its item): under the app's popups, not
// over them. Probing reads a file's length and size the same way, without a first picture;
// only WAV recordings are decoded for speech recognition.
#include "htmlmedia.h"
#include "mediaengine.h"
#include "wasm/wasmmedia.h"

#include <QFile>
#include <QFileInfo>
#include <QPointer>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>

#include <deque>

using namespace Qt::StringLiterals;

namespace brulion::media {

namespace {

using platform::wasm::MediaElement;

HtmlMediaState readState(const MediaElement &element)
{
    double v[8];
    element.read(v);
    return HtmlMediaState{v[0], v[1], v[2] != 0, v[3] != 0, int(v[4]), int(v[5]), int(v[6]), int(v[7])};
}

/// The bytes of a local file's URL ("" for none, or what cannot be read).
QByteArray bytesOf(const QUrl &url, QString *error)
{
    if (url.isEmpty())
        return {};
    QFile file(url.toLocalFile());
    if (!file.open(QIODevice::ReadOnly)) {
        *error = u"cannot read %1"_s.arg(QFileInfo(url.toLocalFile()).fileName());
        return {};
    }
    return file.readAll();
}

class WasmMediaEngine final : public MediaEngine {
public:
    explicit WasmMediaEngine(QObject *parent) : MediaEngine(parent), m_element(true)
    {
        m_tick.setInterval(100);
        connect(&m_tick, &QTimer::timeout, this, &WasmMediaEngine::tick);
        m_tick.start();
    }

    bool available() const override { return true; }
    void setSource(const QUrl &url) override
    {
        m_readError.clear();
        m_pending = -1;
        const QByteArray bytes = bytesOf(url, &m_readError);
        m_hasSource = !bytes.isEmpty();
        m_element.load(bytes, mediaMimeType(url.toLocalFile()));
        Q_EMIT errorChanged();
        tick();
    }
    void play() override { m_element.play(); }
    void pause() override { m_element.pause(); }
    void stop() override
    {
        m_element.pause();
        m_element.seek(0);
    }
    void setPosition(qint64 ms) override
    {
        // (Before its metadata the element takes no position: kept for then.)
        if (m_state.readyState < 1)
            m_pending = ms;
        else
            m_element.seek(double(ms) / 1000);
    }
    qint64 position() const override { return positionMs(m_state); }
    qint64 duration() const override { return durationMs(m_state); }
    bool playing() const override { return isPlaying(m_state); }
    bool loading() const override { return isLoading(m_state, m_hasSource); }
    bool hasVideo() const override { return hasPicture(m_state); }
    void setRate(double rate) override { m_element.setRate(rate); }
    void setVolume(double volume) override
    {
        m_volume = volume;
        m_element.setVolume(m_volume, m_muted);
    }
    void setMuted(bool muted) override
    {
        m_muted = muted;
        m_element.setVolume(m_volume, m_muted);
    }
    void setVideoOutput(QObject *output) override
    {
        m_output = qobject_cast<QQuickItem *>(output);
        place();
    }
    QString error() const override { return !m_readError.isEmpty() ? m_readError : errorText(m_state.error); }

private:
    void tick()
    {
        const HtmlMediaState now = readState(m_element);
        const HtmlMediaChanges c = changesBetween(m_state, now);
        m_state = now;
        if (m_pending >= 0 && now.readyState >= 1)
            m_element.seek(double(std::exchange(m_pending, -1)) / 1000);
        place();
        if (c.position)
            Q_EMIT positionChanged();
        if (c.duration)
            Q_EMIT durationChanged();
        if (c.picture)
            Q_EMIT hasVideoChanged();
        if (c.error)
            Q_EMIT errorChanged();
        if (c.state)
            Q_EMIT stateChanged();
        if (c.ended)
            Q_EMIT ended();
    }

    /// The video's element over its surface (hidden without one, or without a picture).
    void place()
    {
        QQuickItem *item = m_output.data();
        const bool shown =
                item && item->isVisible() && item->window() && item->window()->isVisible() && hasPicture(m_state);
        if (!shown) {
            m_element.place(0, 0, 0, 0, false);
            return;
        }
        const QRectF r = item->mapRectToScene(QRectF(0, 0, item->width(), item->height()))
                                 .intersected(QRectF(QPointF(0, 0), item->window()->size()));
        m_element.place(r.x(), r.y(), r.width(), r.height(), !r.isEmpty());
    }

    MediaElement m_element;
    QTimer m_tick;
    HtmlMediaState m_state;
    bool m_hasSource = false;
    qint64 m_pending = -1;
    double m_volume = 1;
    bool m_muted = false;
    QString m_readError;
    QPointer<QQuickItem> m_output;
};

/// One file at a time in a hidden element: its length and picture's size once its metadata came.
class WasmMediaProber final : public MediaProber {
public:
    explicit WasmMediaProber(QObject *parent) : MediaProber(parent), m_element(true)
    {
        m_tick.setInterval(100);
        connect(&m_tick, &QTimer::timeout, this, &WasmMediaProber::tick);
    }
    void probe(const QUrl &url) override
    {
        m_queue.push_back(url);
        if (!m_tick.isActive())
            next();
    }

private:
    void next()
    {
        while (!m_queue.empty()) {
            m_current = m_queue.front();
            m_queue.pop_front();
            QString error;
            const QByteArray bytes = bytesOf(m_current, &error);
            if (bytes.isEmpty()) {
                MediaInfo info;
                info.error = error.isEmpty() ? u"an empty file"_s : error;
                Q_EMIT probed(m_current, info);
                continue;
            }
            m_element.load(bytes, mediaMimeType(m_current.toLocalFile()));
            m_waited = 0;
            m_tick.start();
            return;
        }
        m_tick.stop();
        m_element.load({}, QString());
    }

    void tick()
    {
        const HtmlMediaState s = readState(m_element);
        // (Ten seconds at most for a file's metadata.)
        if (s.readyState < 1 && s.error == 0 && ++m_waited < 100)
            return;
        MediaInfo info;
        info.ok = s.error == 0 && s.readyState >= 1;
        info.error = info.ok ? QString() : s.error ? errorText(s.error) : u"no answer in time"_s;
        info.durationMs = durationMs(s);
        info.hasVideo = hasPicture(s);
        info.videoSize = info.hasVideo ? QSize(s.videoWidth, s.videoHeight) : QSize();
        m_tick.stop();
        Q_EMIT probed(m_current, info);
        next();
    }

    MediaElement m_element;
    QTimer m_tick;
    std::deque<QUrl> m_queue;
    QUrl m_current;
    int m_waited = 0;
};

} // namespace

std::unique_ptr<MediaEngine> createMediaEngine(QObject *parent)
{
    return std::make_unique<WasmMediaEngine>(parent);
}

bool mediaSupported()
{
    return true;
}

std::unique_ptr<MediaProber> createMediaProber(QObject *parent)
{
    return std::make_unique<WasmMediaProber>(parent);
}

std::optional<QList<float>> decodeAudio(const QString &path, const std::atomic<bool> *cancel, QString *error,
                                        const std::function<void(int)> &)
{
    return decodeWavOnly(path, cancel, error);
}

} // namespace brulion::media
