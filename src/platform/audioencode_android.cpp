// The system's AAC encoder over a WAV file (audioencode.h): AudioEncoder.kt's wavToM4a on a thread
// of its own (it takes as long as the recording's samples to encode), its answer back on the GUI
// thread.
#include "audioencode.h"

#include <QCoreApplication>
#include <QJniObject>
#include <QMetaObject>
#include <QPointer>

#include <thread>

using namespace Qt::StringLiterals;

namespace brulion::platform {

namespace {

constexpr char kClass[] = "io/github/januszbit/brulion/android/AudioEncoder";

/// "" when written, else why not.
QString encode(const QString &wav, const QString &m4a)
{
    const QJniObject answer = QJniObject::callStaticObjectMethod(
            kClass, "wavToM4a", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
            QJniObject::fromString(wav).object<jstring>(), QJniObject::fromString(m4a).object<jstring>());
    if (!answer.isValid())
        return u"the encoder did not answer"_s;
    return answer.toString();
}

} // namespace

WavToM4a wavToM4aEncoder()
{
    return [](const QString &wav, const QString &m4a, std::function<void(bool, const QString &)> done) {
        QPointer<QCoreApplication> app(QCoreApplication::instance());
        std::thread([wav, m4a, done = std::move(done), app] {
            // (A half-written file: AudioEncoder.kt deletes it.)
            const QString error = encode(wav, m4a);
            if (app)
                QMetaObject::invokeMethod(app, [done, error] { done(error.isEmpty(), error); }, Qt::QueuedConnection);
        }).detach();
    };
}

} // namespace brulion::platform
