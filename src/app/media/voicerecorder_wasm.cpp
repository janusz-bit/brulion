// VoiceRecorder in the browser (docs/UI.md "Voice notes" → In the browser): the page's MediaRecorder
// over getUserMedia's microphone (platform's wasm/wasmmedia.h), into MP4, WebM or Ogg — what the
// browser takes (htmlmedia.h recordingTypeOf()); the file goes into the notebook as on the desktop
// once the recording ends. The level from the page's AnalyserNode; no samples for text while
// recording (MediaRecorder hands none over).
#include "htmlmedia.h"
#include "voicerecorder_p.h"
#include "wasm/wasmmedia.h"

#include <QElapsedTimer>
#include <QFile>
#include <QPointer>
#include <QTimer>

using namespace Qt::StringLiterals;

namespace brulion::media {

namespace {

using Mic = platform::wasm::MicRecorder;

struct WasmRecorderBackend final : QObject, VoiceRecorder::Backend {
    explicit WasmRecorderBackend(VoiceRecorder *owner) : VoiceRecorder::Backend(owner)
    {
        m_tick.setInterval(100);
        connect(&m_tick, &QTimer::timeout, this, &WasmRecorderBackend::tick);
    }

    bool available() const override { return !type().mime.isEmpty(); }

    void requestPermission(std::function<void(bool)> done) override
    {
        // The browser asks the user: the microphone is held from then on, recording from open().
        m_mic = std::make_unique<Mic>();
        m_mic->start(type().mime);
        m_permission = std::move(done);
        m_tick.start();
    }

    QString open(bool, int, int) override
    {
        if (!m_mic || m_mic->state() != Mic::State::Ready)
            return VoiceRecorder::tr("The microphone is not available.");
        const RecordingType t = type();
        const QString path = newFile(t.extension);
        setFile(path);
        setFormat(t.extension);
        setDevice(VoiceRecorder::tr("The browser's microphone"));
        setMetered(true);
        m_mic->record();
        m_clock.start();
        m_recorded = 0;
        m_paused = false;
        m_tick.start();
        return QString();
    }

    void pause() override
    {
        if (!m_mic || m_paused)
            return;
        m_mic->pause();
        m_recorded += m_clock.elapsed();
        m_paused = true;
    }

    void resume() override
    {
        if (!m_mic || !m_paused)
            return;
        m_mic->resume();
        m_clock.restart();
        m_paused = false;
    }

    void feed(const QByteArray &) override { }

    void finish(std::function<void(bool, const QString &)> done) override
    {
        if (!m_mic) {
            done(false, VoiceRecorder::tr("Nothing was recorded."));
            return;
        }
        m_done = std::move(done);
        m_mic->finish();
        m_tick.start();
    }

    void abort() override
    {
        m_tick.stop();
        m_done = nullptr;
        m_permission = nullptr;
        if (m_mic)
            m_mic->abort();
        m_mic.reset();
        m_paused = false;
    }

private:
    static RecordingType type()
    {
        return recordingTypeOf([](const QString &mime) { return Mic::supports(mime); });
    }

    qint64 elapsed() const { return m_recorded + (m_paused || !m_clock.isValid() ? 0 : m_clock.elapsed()); }

    void tick()
    {
        if (!m_mic)
            return;
        const Mic::State state = m_mic->state();
        if (m_permission && state != Mic::State::Asking) {
            const auto done = std::exchange(m_permission, nullptr);
            if (state != Mic::State::Ready)
                m_tick.stop();
            done(state == Mic::State::Ready);
            return;
        }
        if (state == Mic::State::Recording) {
            pushLevel(m_mic->level());
            setDuration(elapsed());
            if (full())
                stopByItself();
            return;
        }
        if (!m_done || state == Mic::State::Finishing || state == Mic::State::Paused || state == Mic::State::Ready)
            return;
        m_tick.stop();
        const auto done = std::exchange(m_done, nullptr);
        if (state != Mic::State::Done) {
            done(false, m_mic->error());
            return;
        }
        QFile out(file());
        const QByteArray bytes = m_mic->take();
        const bool ok = !bytes.isEmpty() && out.open(QIODevice::WriteOnly) && out.write(bytes) == bytes.size();
        done(ok, ok ? QString() : bytes.isEmpty() ? VoiceRecorder::tr("Nothing was recorded.") : out.errorString());
    }

    std::unique_ptr<Mic> m_mic;
    QTimer m_tick;
    QElapsedTimer m_clock;
    qint64 m_recorded = 0;
    bool m_paused = false;
    std::function<void(bool)> m_permission;
    std::function<void(bool, const QString &)> m_done;
};

} // namespace

std::unique_ptr<VoiceRecorder::Backend> makeRecorderBackend(VoiceRecorder *owner)
{
    return std::make_unique<WasmRecorderBackend>(owner);
}

} // namespace brulion::media
