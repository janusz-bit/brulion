// decodeWavOnly() (mediaengine.h): a WAV recording read directly, for the builds whose engine
// decodes nothing else (mediaengine_none.cpp, mediaengine_wasm.cpp).
#include "mediaengine.h"

#include <QFile>
#include <QFileInfo>

using namespace Qt::StringLiterals;

namespace brulion::media {

std::optional<QList<float>> decodeWavOnly(const QString &path, const std::atomic<bool> *cancel, QString *error)
{
    const auto failed = [error](const QString &why) {
        if (error)
            *error = why;
        return std::nullopt;
    };
    if (cancel && cancel->load())
        return failed(u"stopped"_s);
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return failed(u"cannot read %1"_s.arg(QFileInfo(path).fileName()));
    QString why;
    const std::optional<Pcm> pcm = readWav(file.readAll(), &why);
    if (!pcm)
        return failed(u"this build of Brulion decodes only WAV recordings (%1)"_s.arg(why));
    return resample(toMono(pcm->samples, pcm->channels), pcm->sampleRate, SpeechSampleRate);
}

} // namespace brulion::media
