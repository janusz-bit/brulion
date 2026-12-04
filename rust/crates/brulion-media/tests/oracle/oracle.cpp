// The C++ media module for the Rust port's differential test (tests/oracle/generate.py). Build
// (inside `nix develop`, from the repository's root, after `scripts/dev-build.sh tst_media` made
// build-clang):
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core oracle.cpp -Wl,--start-group build-clang/src/core/*/*.a \
//       build-clang/3rdparty/bearssl/*.a -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core Qt6Network)
// Each stdin line is "<mode> <input as hex>" (fields of the input joined by U+001F, records by
// U+001E; bytes and floats as hex in a field); each output line the hex of the answer's UTF-8
// (a lone surrogate as U+FFFD, as a facade converts it). Doubles as QString::number(v, 'g', 17),
// floats as the hex of their little-endian bytes.
#include "media/media.h"
#include "media/pcm.h"
#include "media/transcript.h"

#include <QByteArray>
#include <QStringDecoder>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace brulion::media;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);

QString n(qint64 v) { return QString::number(v); }
QString d(double v) { return QString::number(v, 'g', 17); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QString floatsHex(const QList<float> &v)
{
    return QString::fromLatin1(QByteArray(reinterpret_cast<const char *>(v.constData()), v.size() * 4).toHex());
}

QList<float> floatsOf(const QString &hex)
{
    const QByteArray bytes = QByteArray::fromHex(hex.toLatin1());
    QList<float> out(bytes.size() / 4);
    std::memcpy(out.data(), bytes.constData(), out.size() * 4);
    return out;
}

QList<TimedText> timed(const QString &records)
{
    QList<TimedText> out;
    for (const QString &r : records.split(R, Qt::SkipEmptyParts)) {
        const QStringList f = r.split(u'\x1d');
        out.append(TimedText{f.value(0).toLongLong(), f.value(1).toLongLong(), f.value(2)});
    }
    return out;
}

QString timedText(const QList<TimedText> &list)
{
    QStringList out;
    for (const TimedText &t : list)
        out.append(n(t.startMs) + u',' + n(t.endMs) + u',' + t.text);
    return out.join(R);
}

QString answer(const QString &mode, const QString &input)
{
    const QStringList f = input.split(F);
    const auto at = [&](int i) { return f.value(i); };
    if (mode == u"kind")
        return n(int(kindOf(input)));
    if (mode == u"frag") {
        const TimeRange r = parseTimeFragment(input);
        return n(r.startMs) + F + n(r.endMs) + F + b(r.isValid()) + F + timeFragment(r);
    }
    if (mode == u"tfrag")
        return timeFragment(TimeRange{at(0).toLongLong(), at(1).toLongLong()});
    if (mode == u"fmt")
        return formatTime(at(0).toLongLong(), at(1).toLongLong());
    if (mode == u"rec")
        return recordingName(at(0), QDateTime(QDate(at(2).toInt(), at(3).toInt(), at(4).toInt()),
                                              QTime(at(5).toInt(), at(6).toInt())),
                             at(1));
    if (mode == u"wav") {
        QString error;
        const auto pcm = readWav(QByteArray::fromHex(input.toLatin1()), &error);
        if (!pcm)
            return u"E"_s + F + error;
        const QList<float> mono = toMono(pcm->samples, pcm->channels);
        return n(pcm->sampleRate) + F + n(pcm->channels) + F + n(pcm->frames()) + F + n(pcm->durationMs()) + F
               + floatsHex(pcm->samples) + F + floatsHex(mono) + F
               + d(meterLevel(pcm->samples.constData(), pcm->samples.size())) + F
               + floatsHex(resample(mono, pcm->sampleRate, SpeechSampleRate)) + F
               + QString::fromLatin1(wavFile(*pcm).toHex());
    }
    if (mode == u"header")
        return QString::fromLatin1(wavHeader(at(0).toInt(), at(1).toInt(), at(2).toLongLong()).toHex());
    if (mode == u"pcm16") {
        const QList<float> s = floatsOf(input);
        const QByteArray bytes = toPcm16(s.constData(), s.size());
        QList<qint16> ints(bytes.size() / 2);
        std::memcpy(ints.data(), bytes.constData(), bytes.size());
        return QString::fromLatin1(bytes.toHex()) + F + d(meterLevel(s.constData(), s.size())) + F
               + d(meterLevel(ints.constData(), ints.size()));
    }
    if (mode == u"resample")
        return floatsHex(resample(floatsOf(at(0)), at(1).toInt(), at(2).toInt()));
    if (mode == u"mono")
        return floatsHex(toMono(floatsOf(at(0)), at(1).toInt()));
    if (mode == u"text")
        return transcriptText(input.split(R));
    if (mode == u"ends")
        return b(endsSentence(input));
    if (mode == u"sent") { // segments, longest, pause, length, chars
        const QList<TimedText> segments = timed(at(0));
        ParagraphRules rules;
        rules.longestMs = at(1).toLongLong();
        rules.pauseMs = at(2).toLongLong();
        rules.lengthMs = at(3).toLongLong();
        rules.lengthChars = at(4).toInt();
        const QList<TimedText> paragraphs = transcriptParagraphs(segments, rules);
        const MomentLinks links{at(5) == u"1", at(6), at(7).toLongLong()};
        return timedText(transcriptSentences(segments, rules.longestMs)) + F + timedText(paragraphs) + F
               + transcriptBlocks(paragraphs, links).join(R) + F + momentLink(links, at(8).toLongLong());
    }
    if (mode == u"place") { // content, target, near, text segments
        const TranscriptPlace p = placeTranscript(at(0), at(1), at(2).toInt(), transcriptText(at(3).split(R)));
        return n(p.line) + F + p.content;
    }
    if (mode == u"ptimed") { // content, target, near, paragraphs, duration
        const TranscriptPlace p = placeTranscript(at(0), at(1), at(2).toInt(), timed(at(3)), at(4).toLongLong());
        return n(p.line) + F + p.content;
    }
    return u"?"_s;
}

/// A lone surrogate as U+FFFD (what `String::from_utf16_lossy` gives at the bridge).
QByteArray lossyUtf8(const QString &s)
{
    QString out;
    out.reserve(s.size());
    for (qsizetype i = 0; i < s.size(); ++i) {
        const QChar c = s[i];
        if (c.isHighSurrogate() && i + 1 < s.size() && s[i + 1].isLowSurrogate()) {
            out += c;
            out += s[++i];
        } else if (c.isSurrogate()) {
            out += QChar(0xfffd);
        } else {
            out += c;
        }
    }
    return out.toUtf8();
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const QString mode = QString::fromStdString(line.substr(0, space));
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        // (A leading U+FEFF is the input's: QString::fromUtf8() would drop it.)
        QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::ConvertInitialBom);
        const QString text = decoder(input);
        std::cout << lossyUtf8(answer(mode, text)).toHex().constData() << '\n' << std::flush;
    }
    return 0;
}
