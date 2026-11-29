#include "htmlmedia.h"

#include <QFileInfo>
#include <QHash>

#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::media {

namespace {

constexpr int HaveCurrentData = 2;

qint64 toMs(double seconds)
{
    return qint64(std::llround(seconds * 1000));
}

bool knownLength(double seconds)
{
    return std::isfinite(seconds);
}

} // namespace

qint64 positionMs(const HtmlMediaState &s)
{
    return toMs(s.currentTime);
}

qint64 durationMs(const HtmlMediaState &s)
{
    return knownLength(s.duration) ? toMs(s.duration) : -1;
}

bool isLoading(const HtmlMediaState &s, bool hasSource)
{
    return hasSource && s.error == 0 && s.readyState < HaveCurrentData;
}

bool isPlaying(const HtmlMediaState &s)
{
    return !s.paused && !s.ended;
}

bool hasPicture(const HtmlMediaState &s)
{
    return s.videoWidth > 0 && s.videoHeight > 0;
}

QString errorText(int code)
{
    switch (code) {
    case 0: return QString();
    case 1: return u"its loading was stopped"_s;
    case 2: return u"it could not be read"_s;
    case 3: return u"the browser could not decode it"_s;
    case 4: return u"the browser plays no file of this format"_s;
    default: return u"the browser cannot play it"_s;
    }
}

HtmlMediaChanges changesBetween(const HtmlMediaState &before, const HtmlMediaState &now)
{
    HtmlMediaChanges c;
    c.position = positionMs(before) != positionMs(now);
    c.duration = durationMs(before) != durationMs(now);
    c.ended = now.ended && !before.ended;
    c.error = now.error != before.error;
    c.picture = hasPicture(before) != hasPicture(now);
    c.state = before.paused != now.paused || before.ended != now.ended || c.error
              || (before.readyState < HaveCurrentData) != (now.readyState < HaveCurrentData);
    return c;
}

QString mediaMimeType(const QString &fileName)
{
    const QString ext = QFileInfo(fileName).suffix().toLower();
    static const QHash<QString, QString> types{
            {u"mp3"_s, u"audio/mpeg"_s},      {u"m4a"_s, u"audio/mp4"_s},   {u"aac"_s, u"audio/aac"_s},
            {u"ogg"_s, u"audio/ogg"_s},       {u"oga"_s, u"audio/ogg"_s},   {u"opus"_s, u"audio/ogg"_s},
            {u"wav"_s, u"audio/wav"_s},       {u"flac"_s, u"audio/flac"_s}, {u"weba"_s, u"audio/webm"_s},
            {u"webm"_s, u"video/webm"_s},     {u"mp4"_s, u"video/mp4"_s},   {u"m4v"_s, u"video/mp4"_s},
            {u"mov"_s, u"video/quicktime"_s}, {u"ogv"_s, u"video/ogg"_s}};
    return types.value(ext, u"application/octet-stream"_s);
}

RecordingType recordingTypeOf(const std::function<bool(const QString &mime)> &supported)
{
    static const RecordingType kinds[] = {{u"audio/mp4"_s, u"m4a"_s},
                                          {u"audio/webm;codecs=opus"_s, u"webm"_s},
                                          {u"audio/ogg;codecs=opus"_s, u"ogg"_s}};
    for (const RecordingType &k : kinds) {
        if (supported(k.mime))
            return k;
    }
    return {};
}

} // namespace brulion::media
