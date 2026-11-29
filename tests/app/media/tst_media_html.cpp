// The browser's players and recorder (htmlmedia.h, what mediaengine_wasm.cpp and
// voicerecorder_wasm.cpp build on): an HTML media element's state read as the engine's — position,
// length (none while unknown or a stream), loading, the end, the error in words, a picture — what
// changed between two reads, a file's type for its blob, and the recording's type among those the
// browser takes.
#include "htmlmedia.h"

#include <QTest>

#include <cmath>
#include <limits>

using namespace brulion::media;
using namespace Qt::StringLiterals;

class TestMediaHtml : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void stateRead()
    {
        HtmlMediaState s;
        QCOMPARE(positionMs(s), 0);
        QCOMPARE(durationMs(s), -1); // (NaN: no metadata yet)
        QVERIFY(isLoading(s, true));
        QVERIFY(!isLoading(s, false)); // (no file: nothing loads)
        QVERIFY(!isPlaying(s));
        QVERIFY(!hasPicture(s));
        s.duration = std::numeric_limits<double>::infinity(); // (a stream)
        QCOMPARE(durationMs(s), -1);
        s.duration = 61.2345;
        QCOMPARE(durationMs(s), 61235);
        s.currentTime = 1.0004;
        QCOMPARE(positionMs(s), 1000);
        s.readyState = 1; // HAVE_METADATA: still nothing to play
        QVERIFY(isLoading(s, true));
        s.readyState = 2; // HAVE_CURRENT_DATA
        QVERIFY(!isLoading(s, true));
        s.paused = false;
        QVERIFY(isPlaying(s));
        s.ended = true; // (an element at its end is not paused, yet plays nothing)
        QVERIFY(!isPlaying(s));
        s.videoWidth = 640;
        s.videoHeight = 360;
        QVERIFY(hasPicture(s));
        s.videoHeight = 0;
        QVERIFY(!hasPicture(s));
        // An error: not loading any more, its words.
        s = HtmlMediaState{};
        s.error = 4;
        QVERIFY(!isLoading(s, true));
        QVERIFY(errorText(s.error).contains(u"format"_s));
        QCOMPARE(errorText(0), QString());
        QVERIFY(!errorText(1).isEmpty());
        QVERIFY(!errorText(2).isEmpty());
        QVERIFY(!errorText(3).isEmpty());
        QVERIFY(!errorText(99).isEmpty());
    }

    void changes()
    {
        HtmlMediaState a;
        HtmlMediaState b = a;
        QCOMPARE(changesBetween(a, b), HtmlMediaChanges{});
        b.currentTime = 0.5;
        HtmlMediaChanges c = changesBetween(a, b);
        QVERIFY(c.position);
        QVERIFY(!c.duration && !c.state && !c.picture && !c.ended && !c.error);
        // (Less than a millisecond: no change told.)
        b = a;
        b.currentTime = 0.0002;
        QVERIFY(!changesBetween(a, b).position);
        b = a;
        b.duration = 12;
        QVERIFY(changesBetween(a, b).duration);
        QVERIFY(!changesBetween(b, b).duration); // (NaN to NaN too, below)
        QVERIFY(!changesBetween(a, a).duration);
        b = a;
        b.paused = false;
        QVERIFY(changesBetween(a, b).state);
        b = a;
        b.readyState = 4;
        QVERIFY(changesBetween(a, b).state);
        b = a;
        b.videoWidth = 2;
        b.videoHeight = 2;
        QVERIFY(changesBetween(a, b).picture);
        b = a;
        b.ended = true;
        c = changesBetween(a, b);
        QVERIFY(c.ended);
        QVERIFY(c.state);
        QVERIFY(!changesBetween(b, b).ended); // (told once, when it gets there)
        QVERIFY(!changesBetween(b, a).ended);
        b = a;
        b.error = 3;
        c = changesBetween(a, b);
        QVERIFY(c.error);
        QVERIFY(c.state);
    }

    void mimeTypes_data()
    {
        QTest::addColumn<QString>("file");
        QTest::addColumn<QString>("mime");
        QTest::newRow("mp3") << u"Nagranie żółwia.MP3"_s << u"audio/mpeg"_s;
        QTest::newRow("m4a") << u"a.m4a"_s << u"audio/mp4"_s;
        QTest::newRow("ogg") << u"a.ogg"_s << u"audio/ogg"_s;
        QTest::newRow("opus") << u"a.opus"_s << u"audio/ogg"_s;
        QTest::newRow("wav") << u"a.wav"_s << u"audio/wav"_s;
        QTest::newRow("flac") << u"a.flac"_s << u"audio/flac"_s;
        QTest::newRow("webm") << u"a.webm"_s << u"video/webm"_s;
        QTest::newRow("mp4") << u"film.mp4"_s << u"video/mp4"_s;
        QTest::newRow("mov") << u"film.mov"_s << u"video/quicktime"_s;
        QTest::newRow("unknown") << u"a.xyz"_s << u"application/octet-stream"_s;
        QTest::newRow("none") << u"README"_s << u"application/octet-stream"_s;
    }

    void mimeTypes()
    {
        QFETCH(QString, file);
        QTEST(mediaMimeType(file), "mime");
    }

    void recordingType()
    {
        // Safari's MP4 (an .m4a as Android's), else Chrome's WebM, else Firefox's Ogg; none: none.
        const auto pick = [](const QStringList &supported) {
            return recordingTypeOf([&](const QString &mime) { return supported.contains(mime); });
        };
        RecordingType t = pick({u"audio/mp4"_s, u"audio/webm;codecs=opus"_s});
        QCOMPARE(t.mime, u"audio/mp4"_s);
        QCOMPARE(t.extension, u"m4a"_s);
        t = pick({u"audio/webm;codecs=opus"_s, u"audio/ogg;codecs=opus"_s});
        QCOMPARE(t.mime, u"audio/webm;codecs=opus"_s);
        QCOMPARE(t.extension, u"webm"_s);
        t = pick({u"audio/ogg;codecs=opus"_s});
        QCOMPARE(t.extension, u"ogg"_s);
        t = pick({});
        QVERIFY(t.mime.isEmpty());
        QVERIFY(t.extension.isEmpty());
    }
};

QTEST_GUILESS_MAIN(TestMediaHtml)
#include "tst_media_html.moc"
