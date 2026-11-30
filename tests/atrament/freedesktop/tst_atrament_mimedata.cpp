// What a drag offers and a drop reads on the Linux desktop (freedesktop/mimedata.h): text/uri-list's
// file:// URIs as paths and back, the types a drop reads, the data read as DragData, a drag's
// payloads by type.
#include "freedesktop/mimedata.h"

#include <QtTest>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace Qt::StringLiterals;

namespace {

QStringList qt(const std::vector<std::string> &v)
{
    QStringList out;
    for (const std::string &s : v)
        out << QString::fromStdString(s);
    return out;
}

} // namespace

class TestAtramentMimeData : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void textMimeTypes_data();
    void textMimeTypes();
    void filesOfUriList_data()
    {
        QTest::addColumn<QByteArray>("list");
        QTest::addColumn<QStringList>("files");
        QTest::newRow("one, CRLF") << "file:///tmp/a.txt\r\n"_ba << QStringList{u"/tmp/a.txt"_s};
        QTest::newRow("no line end") << "file:///tmp/a.txt"_ba << QStringList{u"/tmp/a.txt"_s};
        QTest::newRow("LF only, two") << "file:///a\nfile:///b\n"_ba << QStringList{u"/a"_s, u"/b"_s};
        QTest::newRow("percent-encoded Polish")
                << "file:///home/ja/za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md\r\n"_ba
                << QStringList{u"/home/ja/zażółć gęślą.md"_s};
        QTest::newRow("raw UTF-8 taken as it is") << "file:///tmp/łódź.txt\r\n"_ba << QStringList{u"/tmp/łódź.txt"_s};
        QTest::newRow("lower-case hex") << "file:///a%2fb%c5%bc"_ba << QStringList{u"/a/bż"_s};
        QTest::newRow("hex letters a and A") << "file:///%4a%4A"_ba << QStringList{u"/JJ"_s};
        QTest::newRow("localhost") << "file://localhost/etc/hosts\r\n"_ba << QStringList{u"/etc/hosts"_s};
        QTest::newRow("another host: not a local file") << "file://serwer/udział/x\r\n"_ba << QStringList{};
        QTest::newRow("comments and blank lines")
                << "# z Nautilusa\r\n\r\nfile:///a\r\n  \r\n"_ba << QStringList{u"/a"_s};
        QTest::newRow("other schemes left out")
                << "https://example.org/a\r\nfile:///b\r\nsmb://x/y\r\n"_ba << QStringList{u"/b"_s};
        QTest::newRow("FILE scheme in capitals") << "FILE:///c\r\n"_ba << QStringList{u"/c"_s};
        QTest::newRow("a bad escape: the line left out") << "file:///a%G1\r\nfile:///b%2\r\nfile:///c"_ba
                                                          << QStringList{u"/c"_s};
        QTest::newRow("an encoded NUL: left out") << "file:///a%00b\r\n"_ba << QStringList{};
        QTest::newRow("no path") << "file://\r\nfile:///\r\n"_ba << QStringList{u"/"_s};
        QTest::newRow("empty") << QByteArray() << QStringList{};
    }
    void filesOfUriList()
    {
        QFETCH(QByteArray, list);
        QFETCH(QStringList, files);
        QCOMPARE(qt(freedesktop::filesOfUriList(list.toStdString())), files);
    }

    void uriListOfFiles()
    {
        const std::vector<std::string> files{"/home/ja/zażółć gęślą.md", "/tmp/a-b_c.~d", "/x/100%#?.txt",
                                             "względna/ścieżka"};
        const std::string list = uriListOf(files);
        QCOMPARE(QString::fromStdString(list),
                 u"file:///home/ja/za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md\r\n"
                 "file:///tmp/a-b_c.~d\r\n"
                 "file:///x/100%25%23%3F.txt\r\n"_s); // (a relative path is no file:// URI)
        QCOMPARE(qt(freedesktop::filesOfUriList(list)),
                 (QStringList{u"/home/ja/zażółć gęślą.md"_s, u"/tmp/a-b_c.~d"_s, u"/x/100%#?.txt"_s}));
        QCOMPARE(QString::fromStdString(uriListOf({})), QString());
    }

    void dropReadTypes_data()
    {
        QTest::addColumn<QStringList>("offered");
        QTest::addColumn<QStringList>("read");
        QTest::newRow("text and files") << QStringList{u"text/uri-list"_s, u"UTF8_STRING"_s, u"text/plain"_s}
                                        << QStringList{u"UTF8_STRING"_s, u"text/uri-list"_s};
        QTest::newRow("text only") << QStringList{u"text/plain;charset=utf-8"_s}
                                   << QStringList{u"text/plain;charset=utf-8"_s};
        QTest::newRow("files only") << QStringList{u"text/uri-list"_s} << QStringList{u"text/uri-list"_s};
        QTest::newRow("neither") << QStringList{u"image/png"_s, u"application/x-kde-cutselection"_s}
                                 << QStringList{};
        QTest::newRow("none") << QStringList{} << QStringList{};
    }
    void dropReadTypes()
    {
        QFETCH(QStringList, offered);
        QFETCH(QStringList, read);
        std::vector<std::string> o;
        for (const QString &t : offered)
            o.push_back(t.toStdString());
        QCOMPARE(qt(freedesktop::dropReadTypes(o)), read);
    }

    void dragDataOfWhatWasRead()
    {
        const DragData d = dragDataOf({{"UTF8_STRING", "przeciągnięte"}, {"text/uri-list", "file:///tmp/%C5%BC.txt\r\n"}});
        QCOMPARE(d.texts.size(), std::size_t(2));
        QCOMPARE(QString::fromStdString(d.texts[0].first), u"text/plain"_s);
        QVERIFY(d.texts[0].second == u"przeciągnięte");
        QCOMPARE(QString::fromStdString(d.texts[1].first), u"text/uri-list"_s);
        QVERIFY(d.texts[1].second == u"file:///tmp/%C5%BC.txt\r\n");
        QCOMPARE(qt(d.files), QStringList{u"/tmp/ż.txt"_s});
        // Nothing read (a source that sent nothing): no data.
        const DragData none = dragDataOf({});
        QVERIFY(none.texts.empty() && none.files.empty());
    }

    // A drag's payloads by the type a reader asks for: its plain text under every copied text type,
    // its files as text/uri-list, other texts by their own type.
    void dragPayloadsOfData()
    {
        DragData d;
        d.texts = {{"text/plain", u"zażółć"}, {"text/html", u"<b>zażółć</b>"}};
        d.files = {"/tmp/ż.txt"};
        const std::vector<std::pair<std::string, std::string>> p = dragPayloads(d);
        QStringList types;
        for (const auto &[type, bytes] : p)
            types << QString::fromStdString(type);
        QCOMPARE(types, (QStringList{u"text/plain;charset=utf-8"_s, u"UTF8_STRING"_s, u"text/plain"_s,
                                     u"text/html"_s, u"text/uri-list"_s}));
        QCOMPARE(QString::fromStdString(p[1].second), u"zażółć"_s);
        QCOMPARE(QString::fromStdString(p[3].second), u"<b>zażółć</b>"_s);
        QCOMPARE(QString::fromStdString(p[4].second), u"file:///tmp/%C5%BC.txt\r\n"_s);
        QCOMPARE(QString::fromStdString(*payloadOf(p, "UTF8_STRING")), u"zażółć"_s);
        QVERIFY(!payloadOf(p, "image/png"));
        // A text/uri-list given as text is not offered twice.
        DragData u;
        u.texts = {{"text/uri-list", u"file:///a\r\n"}};
        u.files = {"/b"};
        const auto q = dragPayloads(u);
        QCOMPARE(q.size(), std::size_t(1));
        QCOMPARE(QString::fromStdString(q[0].second), u"file:///a\r\n"_s);
        QVERIFY(dragPayloads({}).empty());
    }
};

void TestAtramentMimeData::textMimeTypes_data()
{
    QTest::addColumn<QStringList>("offered");
    QTest::addColumn<QString>("chosen"); // empty: none
    QTest::newRow("UTF-8 by name first") << QStringList{u"text/plain"_s, u"UTF8_STRING"_s,
                                                        u"text/plain;charset=utf-8"_s}
                                         << u"text/plain;charset=utf-8"_s;
    QTest::newRow("X11's UTF-8") << QStringList{u"TEXT"_s, u"UTF8_STRING"_s} << u"UTF8_STRING"_s;
    QTest::newRow("upper-case charset") << QStringList{u"text/plain;charset=UTF-8"_s} << u"text/plain;charset=UTF-8"_s;
    QTest::newRow("plain text last") << QStringList{u"image/png"_s, u"text/plain"_s} << u"text/plain"_s;
    QTest::newRow("no text") << QStringList{u"image/png"_s, u"text/uri-list"_s} << QString();
    QTest::newRow("nothing") << QStringList{} << QString();
}

void TestAtramentMimeData::textMimeTypes()
{
    QFETCH(QStringList, offered);
    QFETCH(QString, chosen);
    std::vector<std::string> types;
    for (const QString &t : offered)
        types.push_back(t.toStdString());
    const std::optional<std::string> got = textMimeType(types);
    QCOMPARE(got ? QString::fromStdString(*got) : QString(), chosen);
    // A copy offers UTF-8 by name first: what a reader asks for.
    QCOMPARE(QString::fromStdString(*textMimeType(copiedMimeTypes())), u"text/plain;charset=utf-8"_s);
}

QTEST_GUILESS_MAIN(TestAtramentMimeData)
#include "tst_atrament_mimedata.moc"
