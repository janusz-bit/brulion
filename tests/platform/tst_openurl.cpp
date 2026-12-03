// The app's URL opener (src/platform/openurl.h): none until one is installed (a test opens nothing),
// the URL handed over as it is, an invalid one never reaching it, none again once cleared; a file of
// the desktop handed over (openexternal.h) as its file: URL.
#include "openexternal.h"
#include "openurl.h"

#include <QTest>

using namespace brulion::platform;
using namespace Qt::StringLiterals;

class TestOpenUrl : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void cleanup() { setUrlOpener({}); }

    void noneByDefault() { QVERIFY(!openUrl(QUrl(u"https://example.org"_s))); }

    void handedOverAsItIs()
    {
        QList<QUrl> opened;
        bool answer = true;
        setUrlOpener([&](const QUrl &url) {
            opened.append(url);
            return answer;
        });
        const QUrl wiki(u"https://pl.wikipedia.org/wiki/Zażółć gęślą jaźń"_s);
        QVERIFY(openUrl(wiki));
        answer = false; // (nothing on the system took it)
        QVERIFY(!openUrl(QUrl::fromLocalFile(u"/home/u/Notatki/kopie zapasowe"_s)));
        QCOMPARE(opened.size(), 2);
        QCOMPARE(opened.at(0), wiki);
        QCOMPARE(opened.at(0).toString(QUrl::FullyEncoded),
                 u"https://pl.wikipedia.org/wiki/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85%20ja%C5%BA%C5%84"_s);
        QCOMPARE(opened.at(1).toLocalFile(), u"/home/u/Notatki/kopie zapasowe"_s);
        // Invalid: never handed over.
        QVERIFY(!openUrl(QUrl()));
        QVERIFY(!openUrl(QUrl(u"http://[nie-host"_s)));
        QCOMPARE(opened.size(), 2);
        setUrlOpener({});
        QVERIFY(!openUrl(wiki));
        QCOMPARE(opened.size(), 2);
    }

#if !defined(Q_OS_ANDROID) && !defined(Q_OS_WASM)
    void aDesktopFileGoesAsItsUrl()
    {
        QList<QUrl> opened;
        setUrlOpener([&](const QUrl &url) {
            opened.append(url);
            return true;
        });
        QCOMPARE(openFileExternally(u"/home/u/Notatki/plan łąki.pdf"_s, u"application/pdf"_s, u"plan łąki.pdf"_s),
                 OpenResult::Opened);
        QCOMPARE(opened, QList<QUrl>{QUrl::fromLocalFile(u"/home/u/Notatki/plan łąki.pdf"_s)});
        setUrlOpener([](const QUrl &) { return false; });
        QCOMPARE(openFileExternally(u"/home/u/x.pdf"_s, u"application/pdf"_s, u"x.pdf"_s), OpenResult::Failed);
    }
#endif
};

QTEST_GUILESS_MAIN(TestOpenUrl)
#include "tst_openurl.moc"
