// The browser build's self-tests (src/app/diag/webselftest.h, run in browsers by tests/web) on the
// desktop: the facts of a freehand line, the texts a scene shows, pictures from the internet
// settling on the real Workspace (against a tiny HTTP server on 127.0.0.1) and the export with
// copies after them, a picture that never answers, the pen's report of a drawing canvas.
// Offscreen with the software scene graph.
#include "mediaengine.h"
#include "webselftest.h"

#include "drawingcanvas.h"
#include "workspace.h"
#include "workspacechats.h"

#include "drawing/drawing.h"

#include "../minihttpserver.h"

#include <QBuffer>
#include <QDir>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSaveFile>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTcpServer>
#include <QTemporaryDir>
#include <QTest>
#include <QTimer>

#include <memory>

using namespace Qt::StringLiterals;
using brulion::diag::PenSelfTest;
using brulion::diag::WebPicturesSelfTest;
using brulion::drawingview::DrawingCanvas;
using brulion::shell::Workspace;

namespace {

bool writeFile(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QSaveFile f(file);
    return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size() && f.commit();
}

QByteArray pngBytes()
{
    QImage image(64, 48, QImage::Format_RGB32);
    image.fill(QColor(u"#ff00ff"_s));
    QBuffer buffer;
    buffer.open(QIODevice::WriteOnly);
    image.save(&buffer, "PNG");
    return buffer.data();
}

const QByteArray svgBytes =
        R"(<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#00ff00"/></svg>)";

/// A port nobody listens on (taken, then let go).
quint16 closedPort()
{
    QTcpServer server;
    server.listen(QHostAddress::LocalHost);
    const quint16 port = server.serverPort();
    server.close();
    return port;
}

/// Collects what a self-test publishes.
struct Published {
    QList<std::pair<QByteArray, QJsonObject>> results;
    brulion::diag::PublishFn fn()
    {
        return [this](const char *name, const QJsonObject &result) { results.append({QByteArray(name), result}); };
    }
    QJsonObject last(const char *name) const
    {
        for (auto it = results.crbegin(); it != results.crend(); ++it) {
            if (it->first == name)
                return it->second;
        }
        return {};
    }
    QList<QByteArray> names() const
    {
        QList<QByteArray> out;
        for (const auto &r : results)
            out.append(r.first);
        return out;
    }
};

QJsonObject pictureOf(const QJsonObject &report, const QString &url)
{
    for (const QJsonValue &p : report.value(u"pictures"_s).toArray()) {
        if (p.toObject().value(u"url"_s).toString() == url)
            return p.toObject();
    }
    return {};
}

} // namespace

class TestWebSelfTest : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;
    int m_n = 0;

    std::unique_ptr<Workspace> openVault(const QHash<QString, QByteArray> &files)
    {
        const QString root = m_tmp.filePath(u"Brulion %1"_s.arg(++m_n));
        for (auto it = files.cbegin(); it != files.cend(); ++it) {
            if (!writeFile(root + u'/' + it.key(), it.value()))
                qWarning() << "cannot write" << it.key();
        }
        auto ws = std::make_unique<Workspace>();
        ws->sync()->setSyncthingDiscovery(false);
        ws->setWebPictureCacheDir(m_tmp.filePath(u"cache-%1"_s.arg(m_n)));
        QString error;
        if (!ws->open(root, root + u"-stan"_s, &error))
            qWarning() << error;
        ws->finishIndexing();
        return ws;
    }

private Q_SLOTS:
    void strokeFacts_data()
    {
        QTest::addColumn<QList<double>>("pressures");
        QTest::addColumn<bool>("simulate");
        QTest::addColumn<bool>("highlighter");
        QTest::addColumn<double>("width");
        QTest::addColumn<QList<double>>("expected"); // min, max, first, last ([] → null)

        QTest::newRow("pióro, nacisk 0,1→0,9")
                << QList<double>{0.1, 0.35, 0.6, 0.9} << false << false << 1.0 << QList<double>{0.1, 0.9, 0.1, 0.9};
        QTest::newRow("stały nacisk") << QList<double>{0.5, 0.5, 0.5} << true << false << 2.0
                                      << QList<double>{0.5, 0.5, 0.5, 0.5};
        QTest::newRow("zakreślacz") << QList<double>{0.3, 0.8, 0.4} << false << true << 6.0
                                    << QList<double>{0.3, 0.8, 0.3, 0.4};
        QTest::newRow("linia bez punktów") << QList<double>{} << true << false << 1.0 << QList<double>{};
        QTest::newRow("nacisk poza zakresem 1,4 / −0,3")
                << QList<double>{1.4, -0.3, 0.7} << false << false << 0.5 << QList<double>{-0.3, 1.4, 1.4, 0.7};
    }

    void strokeFacts()
    {
        QFETCH(QList<double>, pressures);
        QFETCH(bool, simulate);
        QFETCH(bool, highlighter);
        QFETCH(double, width);
        QFETCH(QList<double>, expected);
        brulion::drawing::Stroke stroke;
        for (qsizetype i = 0; i < pressures.size(); ++i)
            stroke.points.append({double(10 * i), 5.0, pressures.at(i)});
        stroke.simulatePressure = simulate;
        stroke.tool = highlighter ? brulion::drawing::Tool::Highlighter : brulion::drawing::Tool::Pen;
        stroke.width = width;
        const QJsonObject facts = brulion::diag::strokeFacts(stroke);
        QCOMPARE(facts.value(u"tool"_s).toString(), highlighter ? u"highlighter"_s : u"pen"_s);
        QCOMPARE(facts.value(u"simulatePressure"_s).toBool(), simulate);
        QCOMPARE(facts.value(u"points"_s).toInt(), int(pressures.size()));
        QCOMPARE(facts.value(u"width"_s).toDouble(), width);
        const QStringList keys{u"pressureMin"_s, u"pressureMax"_s, u"pressureFirst"_s, u"pressureLast"_s};
        for (qsizetype i = 0; i < keys.size(); ++i) {
            const QJsonValue v = facts.value(keys.at(i));
            if (expected.isEmpty()) {
                QVERIFY2(v.isNull(), qPrintable(keys.at(i)));
            } else {
                QVERIFY2(v.isDouble(), qPrintable(keys.at(i)));
                QCOMPARE(v.toDouble(), expected.at(i));
            }
        }
    }

    void shownTextsFindsVisibleOnly()
    {
        QQuickWindow window;
        window.resize(400, 300);
        QQmlEngine engine;
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            Column {
                Text { objectName: "webPictureText"; text: "Łąka — zażółć" }
                Text { objectName: "webPictureText"; text: "ukryty"; visible: false }
                Item { visible: false; Text { objectName: "webPictureText"; text: "w ukrytym" } }
                Item { opacity: 0; Text { objectName: "webPictureText"; text: "przezroczysty" } }
                Text { objectName: "inny"; text: "inna nazwa" }
                Repeater { model: 2; Text { objectName: "webPictureText"; text: "wiersz " + index } }
                Rectangle { objectName: "webPictureText"; width: 4; height: 4 }
            }
        )",
                          QUrl());
        std::unique_ptr<QObject> object(component.create());
        QVERIFY2(object, qPrintable(component.errorString()));
        auto *item = qobject_cast<QQuickItem *>(object.get());
        QVERIFY(item);
        item->setParentItem(window.contentItem());
        QCOMPARE(brulion::diag::shownTexts(window.contentItem(), u"webPictureText"_s),
                 (QStringList{u"Łąka — zażółć"_s, u"wiersz 0"_s, u"wiersz 1"_s}));
        QCOMPARE(brulion::diag::shownTexts(window.contentItem(), u"brak"_s), QStringList());
        QCOMPARE(brulion::diag::shownTexts(nullptr, u"webPictureText"_s), QStringList());
    }

    // The pictures of a journal as a browser page on https sees them (the desktop has no CORS
    // or mixed content: closed ports stand for them), then the export with copies.
    void webPicturesSettleAndExport()
    {
        MiniHttpServer server;
        server.bodies.insert("/%C5%82%C4%85ka.png", pngBytes());
        server.bodies.insert("/strona.html", "<!doctype html><title>Strona</title><p>Zażółć</p>");
        server.bodies.insert("/galeria-%C5%BC%C3%B3%C5%82w.svg", svgBytes);
        const QString port = QString::number(closedPort());
        const QString ok = server.url(u"/łąka.png"_s);
        const QString http = u"http://127.0.0.1:%1/x.png"_s.arg(port);
        const QString https = u"https://127.0.0.1:%1/zdj%C4%99cie.png"_s.arg(port);
        const QString missing = server.url(u"/brak.png"_s);
        const QString page = server.url(u"/strona.html"_s);
        const QString gallery = server.url(u"/galeria-żółw.svg"_s);
        const QString journal =
                u"- Łąka: ![łąka](%1)\n- ![obraz](%2)\n- ![zdjęcie](%3)\n- ![brak](%4)\n"
                u"- ![strona](%5)\n- zwykły tekst, zażółć gęślą jaźń\n"_s.arg(ok, http, https, missing, page);
        auto ws = openVault({{u"journals/2026-10-14.md"_s, journal.toUtf8()},
                             {u"Galeria.md"_s, u"- ![żółw](%1)\n"_s.arg(gallery).toUtf8()}});
        QVERIFY(ws->isOpen());
        ws->setWebPictureHostCheck([](const QString &) { return false; }); // 127.0.0.1 as the internet
        ws->setWebPageScheme(u"HTTPS"_s);
        QCOMPARE(ws->webPageScheme(), u"https"_s);
        ws->setWebPicturesShown(true);

        Published published;
        WebPicturesSelfTest::Options options;
        options.page = u"journals/2026-10-14.md"_s;
        options.uiGraceMs = 0;
        options.settleMs = 20000;
        WebPicturesSelfTest test(ws.get(), options, published.fn());
        QSignalSpy finished(&test, &WebPicturesSelfTest::finished);
        test.start();
        QTRY_COMPARE_WITH_TIMEOUT(finished.size(), 1, 30000);
        QCOMPARE(published.names(), (QList<QByteArray>{"brulionWebPictureSelfTest", "brulionExportSelfTest"}));

        const QJsonObject pictures = published.last("brulionWebPictureSelfTest");
        QCOMPARE(pictures, test.picturesReport());
        QCOMPARE(pictures.value(u"page"_s).toString(), options.page);
        QCOMPARE(pictures.value(u"pageScheme"_s).toString(), u"https"_s);
        QVERIFY(pictures.value(u"done"_s).toBool());
        QCOMPARE(pictures.value(u"refused"_s), QJsonValue(false));
        QVERIFY(!pictures.value(u"timedOut"_s).toBool());
        QVERIFY(!pictures.contains(u"shownTexts"_s)); // no window
        const QJsonArray all = pictures.value(u"pictures"_s).toArray();
        QCOMPARE(all.size(), 5); // as written, in the order of the page
        QCOMPARE(all.at(0).toObject().value(u"url"_s).toString(), ok);
        for (const QJsonValue &p : all)
            QVERIFY(!p.toObject().value(u"uiFetched"_s).toBool()); // no editor here
        const QJsonObject ready = pictureOf(pictures, ok);
        QCOMPARE(ready.value(u"state"_s).toString(), u"ready"_s);
        QCOMPARE(ready.value(u"format"_s).toString(), u"png"_s);
        QCOMPARE(ready.value(u"error"_s).toString(), QString());
        const QString httpError = pictureOf(pictures, http).value(u"error"_s).toString();
        QCOMPARE(pictureOf(pictures, http).value(u"state"_s).toString(), u"failed"_s);
        QVERIFY2(httpError.contains(u"http://"_s) && httpError.contains(u"https://"_s)
                         && !httpError.contains(u"(CORS)"_s),
                 qPrintable(httpError));
        const QString corsError = pictureOf(pictures, https).value(u"error"_s).toString();
        QVERIFY2(corsError.contains(u"(CORS)"_s) && corsError.contains(u"127.0.0.1"_s), qPrintable(corsError));
        QVERIFY(pictureOf(pictures, missing).value(u"error"_s).toString().contains(u"404"_s));
        const QString notPicture = pictureOf(pictures, page).value(u"error"_s).toString();
        QVERIFY2(notPicture.contains(u"127.0.0.1"_s) && !notPicture.contains(u"(CORS)"_s), qPrintable(notPicture));

        const QJsonObject exported = published.last("brulionExportSelfTest");
        QCOMPARE(exported, test.exportReport());
        QCOMPARE(exported.value(u"state"_s).toString(), u"ready"_s); // not a browser: nothing saved
        QVERIFY(!exported.value(u"saved"_s).toBool());
        QCOMPARE(exported.value(u"format"_s).toString(), u"html-single"_s);
        QCOMPARE(exported.value(u"scope"_s).toString(), u"vault"_s);
        QVERIFY(exported.value(u"fileName"_s).toString().endsWith(u".html"_s));
        QVERIFY(exported.value(u"bytes"_s).toDouble() > 1000);
        // The cached picture and the gallery's, fetched by the export itself.
        QCOMPARE(exported.value(u"dataPictures"_s).toInt(), 2);
        QCOMPARE(server.requests.count("/galeria-%C5%BC%C3%B3%C5%82w.svg"), 1); // not on the page: once
        QCOMPARE(server.requests.count("/%C5%82%C4%85ka.png"), 1);              // the export took the cached copy
        const QJsonArray warnings = exported.value(u"warnings"_s).toArray();
        QCOMPARE(warnings.size(), 4);
        for (const QJsonValue &w : warnings)
            QVERIFY2(w.toString().contains(u"127.0.0.1"_s), qPrintable(w.toString()));
    }

    void webPicturesTimeout()
    {
        MiniHttpServer server;
        server.stalled.insert("/czeka%C5%82.png");
        const QString stalled = server.url(u"/czekał.png"_s);
        auto ws = openVault({{u"Strona.md"_s, u"![](%1)\n"_s.arg(stalled).toUtf8()}});
        ws->setWebPictureHostCheck([](const QString &) { return false; });
        ws->setWebPicturesShown(true); // no editor: the test's look fetches it
        Published published;
        WebPicturesSelfTest::Options options;
        options.page = u"Strona.md"_s;
        options.uiGraceMs = 100;
        options.settleMs = 500;
        options.exportCopies = false;
        WebPicturesSelfTest test(ws.get(), options, published.fn());
        QSignalSpy finished(&test, &WebPicturesSelfTest::finished);
        test.start();
        QTRY_COMPARE_WITH_TIMEOUT(finished.size(), 1, 10000);
        QCOMPARE(published.names(), QList<QByteArray>{"brulionWebPictureSelfTest"});
        const QJsonObject report = published.last("brulionWebPictureSelfTest");
        QVERIFY(report.value(u"timedOut"_s).toBool());
        QCOMPARE(report.value(u"pageScheme"_s).toString(), QString());
        QCOMPARE(pictureOf(report, stalled).value(u"state"_s).toString(), u"loading"_s);
        QVERIFY(report.value(u"elapsedMs"_s).toDouble() >= 500);
        QTRY_COMPARE(server.requests.size(), 1);
    }

    // The editor's rows show a failure a moment after it is told: the report waits for them (a
    // row never shown: up to uiSettleMs).
    void webPicturesWaitForTheEditorsMessages()
    {
        MiniHttpServer server;
        server.bodies.insert("/ukryta-strona.html", "<!doctype html><p>Zażółć</p>");
        const QString missing = server.url(u"/brak-zdjęcia.png"_s);
        const QString hidden = server.url(u"/ukryta-strona.html"_s); // another message: no picture
        auto ws = openVault({{u"Strona.md"_s, u"- ![](%1)\n- ![](%2)\n"_s.arg(missing, hidden).toUtf8()}});
        ws->setWebPictureHostCheck([](const QString &) { return false; });
        ws->setWebPicturesShown(true);
        QQuickWindow window;
        window.resize(300, 200);
        QQmlEngine engine;
        QQmlComponent component(&engine);
        component.setData("import QtQuick\nText { objectName: \"webPictureText\" }", QUrl());
        std::unique_ptr<QObject> text(component.create());
        QVERIFY2(text, qPrintable(component.errorString()));
        qobject_cast<QQuickItem *>(text.get())->setParentItem(window.contentItem());
        // The "editor": shows the first picture's message 400 ms after it failed.
        connect(ws.get(), &Workspace::webPictureChanged, text.get(), [&](const QString &url) {
            if (url != missing || ws->webPicture(url).value(u"state"_s).toString() != u"failed")
                return;
            QTimer::singleShot(400, text.get(), [&] {
                text->setProperty("text", ws->webPicture(missing).value(u"error"_s).toString());
            });
        });
        Published published;
        WebPicturesSelfTest::Options options;
        options.page = u"Strona.md"_s;
        options.uiGraceMs = 0;
        options.uiSettleMs = 2000;
        options.exportCopies = false;
        WebPicturesSelfTest test(ws.get(), options, published.fn(), &window);
        QSignalSpy finished(&test, &WebPicturesSelfTest::finished);
        QElapsedTimer clock;
        clock.start();
        test.start();
        QTRY_COMPARE_WITH_TIMEOUT(finished.size(), 1, 10000);
        const QJsonObject report = published.last("brulionWebPictureSelfTest");
        const QString error = pictureOf(report, missing).value(u"error"_s).toString();
        QVERIFY(error.contains(u"404"_s));
        QCOMPARE(report.value(u"shownTexts"_s).toArray(), QJsonArray{error});
        // The second picture's message never shows: the report waited uiSettleMs for it.
        QCOMPARE(pictureOf(report, hidden).value(u"state"_s).toString(), u"failed"_s);
        QVERIFY(clock.elapsed() >= 2000);
    }

    void webPicturesOfAMissingPage()
    {
        auto ws = openVault({{u"Strona.md"_s, "- zażółć\n"}});
        ws->setWebPicturesShown(true);
        Published published;
        WebPicturesSelfTest::Options options;
        options.page = u"Nie ma takiej.md"_s;
        options.exportCopies = false;
        WebPicturesSelfTest test(ws.get(), options, published.fn());
        QSignalSpy finished(&test, &WebPicturesSelfTest::finished);
        test.start();
        QTRY_COMPARE_WITH_TIMEOUT(finished.size(), 1, 5000);
        const QJsonObject report = published.last("brulionWebPictureSelfTest");
        QVERIFY(report.value(u"done"_s).toBool());
        QVERIFY(!report.value(u"timedOut"_s).toBool());
        QVERIFY(report.value(u"pictures"_s).toArray().isEmpty());
    }

    // A device that asks before showing pictures from the internet (a link to the site must not
    // fetch them, nor export the notebook): the test refuses — no request, no export.
    void webPicturesRefusedWhenTheDeviceAsks_data()
    {
        QTest::addColumn<bool>("exportCopies");
        QTest::addColumn<bool>("withWindow");
        QTest::newRow("z eksportem kopii") << true << false;
        QTest::newRow("bez eksportu, z oknem") << false << true;
    }
    void webPicturesRefusedWhenTheDeviceAsks()
    {
        QFETCH(bool, exportCopies);
        QFETCH(bool, withWindow);
        MiniHttpServer server;
        server.bodies.insert("/%C5%82%C4%85ka.png", pngBytes());
        server.bodies.insert("/galeria-%C5%BC%C3%B3%C5%82w.svg", svgBytes);
        const QString picture = server.url(u"/łąka.png"_s);
        auto ws = openVault({{u"journals/2026-10-14.md"_s, u"- Łąka ![łąka](%1)\n"_s.arg(picture).toUtf8()},
                             {u"Galeria.md"_s, u"- ![żółw](%1)\n"_s.arg(server.url(u"/galeria-żółw.svg"_s)).toUtf8()}});
        ws->setWebPictureHostCheck([](const QString &) { return false; });
        QVERIFY(!ws->webPicturesShown());
        QQuickWindow window;
        Published published;
        WebPicturesSelfTest::Options options;
        options.page = u"journals/2026-10-14.md"_s;
        options.uiGraceMs = 0;
        options.exportCopies = exportCopies;
        WebPicturesSelfTest test(ws.get(), options, published.fn(), withWindow ? &window : nullptr);
        QSignalSpy finished(&test, &WebPicturesSelfTest::finished);
        test.start();
        QCOMPARE(finished.size(), 1); // at once
        QCOMPARE(published.names(), QList<QByteArray>{"brulionWebPictureSelfTest"});
        const QJsonObject report = published.last("brulionWebPictureSelfTest");
        QCOMPARE(report, test.picturesReport());
        QVERIFY(report.value(u"done"_s).toBool());
        QVERIFY(report.value(u"refused"_s).toBool());
        QVERIFY(!report.value(u"error"_s).toString().isEmpty());
        QCOMPARE(report.value(u"page"_s).toString(), options.page);
        QVERIFY(report.value(u"pictures"_s).toArray().isEmpty());
        QVERIFY(test.exportReport().isEmpty());
        QTest::qWait(300);
        QCOMPARE(server.requests, QList<QByteArray>());
        QCOMPARE(published.names().size(), 1);
        QCOMPARE(ws->webPicture(picture).value(u"state"_s).toString(), u"ask"_s); // still waits for "Show"
    }

    // A picture from the local network waits for "Show" even with the setting on: the test
    // reports it as "ask" (settled, not timed out) and never asks for it.
    void webPicturesNeverAskForTheLocalNetwork()
    {
        MiniHttpServer server;
        server.bodies.insert("/zdj%C4%99cie-z-NAS.png", pngBytes());
        const QString picture = server.url(u"/zdjęcie-z-NAS.png"_s);
        auto ws = openVault({{u"Strona.md"_s, u"- Zażółć ![NAS](%1)\n"_s.arg(picture).toUtf8()}});
        ws->setWebPictureHostCheck([](const QString &) { return true; }); // 127.0.0.1: the local network
        ws->setWebPicturesShown(true);
        Published published;
        WebPicturesSelfTest::Options options;
        options.page = u"Strona.md"_s;
        options.uiGraceMs = 0;
        options.settleMs = 5000;
        options.exportCopies = false;
        WebPicturesSelfTest test(ws.get(), options, published.fn());
        QSignalSpy finished(&test, &WebPicturesSelfTest::finished);
        test.start();
        QTRY_COMPARE_WITH_TIMEOUT(finished.size(), 1, 3000);
        const QJsonObject report = published.last("brulionWebPictureSelfTest");
        QVERIFY(!report.value(u"refused"_s).toBool());
        QVERIFY(!report.value(u"timedOut"_s).toBool());
        QCOMPARE(pictureOf(report, picture).value(u"state"_s).toString(), u"ask"_s);
        QTest::qWait(300);
        QCOMPARE(server.requests, QList<QByteArray>());
    }

    void penReportsTheCanvas()
    {
        QQuickWindow window;
        window.resize(600, 500);
        // A preview (no input) larger than the editor's paper is not the one.
        auto *preview = new DrawingCanvas(window.contentItem());
        preview->setSize(QSizeF(600, 500));
        preview->setInteractive(false);
        preview->setZ(-1);
        auto *canvas = new DrawingCanvas(window.contentItem());
        canvas->setPosition(QPointF(20, 40));
        canvas->setSize(QSizeF(400, 300));
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        QCOMPARE(canvas->load({}), QString());

        Published published;
        PenSelfTest test(&window, published.fn());
        test.start();
        QJsonObject report = published.last("brulionPenSelfTest");
        QVERIFY(report.value(u"found"_s).toBool());
        QVERIFY(report.value(u"editable"_s).toBool());
        QVERIFY(!report.value(u"modified"_s).toBool());
        QVERIFY(!report.value(u"stylusSeen"_s).toBool());
        QCOMPARE(report.value(u"zoom"_s).toDouble(), 1.0);
        QCOMPARE(report.value(u"strokeCount"_s).toInt(), 0);
        const QJsonObject rect = report.value(u"canvas"_s).toObject();
        QCOMPARE(rect.value(u"x"_s).toDouble(), 20.0);
        QCOMPARE(rect.value(u"y"_s).toDouble(), 40.0);
        QCOMPARE(rect.value(u"width"_s).toDouble(), 400.0);
        QCOMPARE(rect.value(u"height"_s).toDouble(), 300.0);

        // A mouse line in window coordinates: its bounds come back in them.
        QTest::mousePress(&window, Qt::LeftButton, {}, QPoint(60, 100));
        for (int i = 1; i <= 20; ++i)
            QTest::mouseMove(&window, QPoint(60 + 12 * i, 100 + 3 * i));
        QTest::mouseRelease(&window, Qt::LeftButton, {}, QPoint(300, 160));
        QCOMPARE(canvas->strokeCount(), 1);
        report = published.last("brulionPenSelfTest");
        QCOMPARE(report, test.report());
        QCOMPARE(report.value(u"strokeCount"_s).toInt(), 1);
        QCOMPARE(report.value(u"elements"_s).toInt(), 1);
        QCOMPARE(report.value(u"changes"_s).toInt(), 1);
        QVERIFY(report.value(u"modified"_s).toBool()); // not saved yet
        const QJsonObject stroke = report.value(u"strokes"_s).toArray().first().toObject();
        QCOMPARE(stroke.value(u"tool"_s).toString(), u"pen"_s);
        QVERIFY(stroke.value(u"simulatePressure"_s).toBool());
        QVERIFY(stroke.value(u"points"_s).toInt() >= 10);
        const QJsonObject bounds = stroke.value(u"bounds"_s).toObject();
        QVERIFY(qAbs(bounds.value(u"x"_s).toDouble() - 60) <= 3);
        QVERIFY(qAbs(bounds.value(u"y"_s).toDouble() - 100) <= 3);
        QVERIFY(qAbs(bounds.value(u"x"_s).toDouble() + bounds.value(u"width"_s).toDouble() - 300) <= 3);
        QVERIFY(qAbs(bounds.value(u"y"_s).toDouble() + bounds.value(u"height"_s).toDouble() - 160) <= 3);

        // Saved (DrawingView: markSaved): told at once.
        canvas->markSaved(canvas->fileBytes());
        QVERIFY(!published.last("brulionPenSelfTest").value(u"modified"_s).toBool());

        // Moved and zoomed: the bounds follow the view.
        canvas->zoomBy(2, 0, 0);
        report = published.last("brulionPenSelfTest");
        QCOMPARE(report.value(u"zoom"_s).toDouble(), 2.0);
        const QJsonObject zoomed =
                report.value(u"strokes"_s).toArray().first().toObject().value(u"bounds"_s).toObject();
        QVERIFY(zoomed.value(u"width"_s).toDouble() > 1.8 * bounds.value(u"width"_s).toDouble());

        // Undo is a change too: no lines left.
        canvas->undo();
        report = published.last("brulionPenSelfTest");
        QCOMPARE(report.value(u"strokeCount"_s).toInt(), 0);
        QCOMPARE(report.value(u"changes"_s).toInt(), 2);
    }

    void penWithoutACanvas()
    {
        QQuickWindow window;
        window.resize(300, 200);
        auto *hidden = new DrawingCanvas(window.contentItem());
        hidden->setSize(QSizeF(300, 200));
        hidden->setVisible(false);
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        Published published;
        PenSelfTest test(&window, published.fn());
        test.setDeadlineMs(300);
        test.start();
        QVERIFY(published.results.isEmpty());
        QTRY_COMPARE(published.results.size(), 1);
        const QJsonObject report = published.last("brulionPenSelfTest");
        QVERIFY(!report.value(u"found"_s).toBool());
        QCOMPARE(report.value(u"error"_s).toString(), u"no drawing canvas on screen"_s);
        QCOMPARE(test.report(), report);
        // A window gone: the same answer, no crash.
        PenSelfTest none(nullptr, published.fn());
        none.setDeadlineMs(0);
        none.start();
        QCOMPARE(published.results.size(), 2);
    }

    // The path parts of a link on screen (?selftest=linkparts): the boxes of the links of the shown
    // text holding a part: link, in window coordinates, one per href, left to right.
    void linkPartsReportsTheBoxes()
    {
        QQuickWindow window;
        window.resize(600, 300);
        QQmlEngine engine;
        QQmlComponent component(&engine);
        component.setData(R"(
            import QtQuick
            Item {
                Text { text: "bez linków"; visible: false }
                Text {
                    x: 30; y: 50; width: 500
                    textFormat: Text.RichText
                    font.pixelSize: 18
                    text: 'Zapytać się <a href="part:1:Firma%2FAdam%20co%C5%9Btam">Firma</a>'
                          + '<span>/</span><a href="page:Firma%2FAdam%20co%C5%9Btam">Adam cośtam</a> o to'
                }
            }
        )",
                          QUrl());
        std::unique_ptr<QObject> object(component.create());
        QVERIFY2(object, qPrintable(component.errorString()));
        auto *item = qobject_cast<QQuickItem *>(object.get());
        QVERIFY(item);
        item->setParentItem(window.contentItem());
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));

        Published published;
        brulion::diag::LinkPartsSelfTest test(&window, nullptr, published.fn());
        test.start();
        const QJsonObject report = published.last("brulionLinkPartsSelfTest");
        QVERIFY(report.value(u"ready"_s).toBool());
        const QJsonArray parts = report.value(u"parts"_s).toArray();
        QCOMPARE(parts.size(), 2);
        const QJsonObject part = parts.at(0).toObject();
        const QJsonObject page = parts.at(1).toObject();
        QCOMPARE(part.value(u"href"_s).toString(), u"part:1:Firma%2FAdam%20co%C5%9Btam"_s);
        QCOMPARE(page.value(u"href"_s).toString(), u"page:Firma%2FAdam%20co%C5%9Btam"_s);
        QVERIFY(part.value(u"x"_s).toDouble() > 30 + 40); // after "Zapytać się"
        QVERIFY(part.value(u"x"_s).toDouble() + part.value(u"width"_s).toDouble() < page.value(u"x"_s).toDouble());
        QVERIFY(part.value(u"y"_s).toDouble() >= 50 && part.value(u"y"_s).toDouble() < 80);
        QCOMPARE(report.value(u"route"_s).toObject().value(u"view"_s).toString(), QString());
        // Published once while nothing changes.
        QTest::qWait(600);
        QCOMPARE(published.names().count("brulionLinkPartsSelfTest"), 1);
        // The text gone: not ready.
        item->setVisible(false);
        QTRY_VERIFY(!published.last("brulionLinkPartsSelfTest").value(u"ready"_s).toBool());
    }

    // The players (?selftest=media): a second of a tone written, probed, played muted — here with
    // this build's engine (Qt Multimedia, or none), in the browser the page's own element; the
    // report comes once, with the file's length.
    void mediaPlaysATone()
    {
        Published published;
        auto *test = new brulion::diag::MediaSelfTest(published.fn(), this);
        test->start();
        QTRY_VERIFY_WITH_TIMEOUT(!published.last("brulionMediaSelfTest").isEmpty(), 25000);
        const QJsonObject report = published.last("brulionMediaSelfTest");
        const QJsonObject probed = report.value(u"probed"_s).toObject();
        const QJsonObject played = report.value(u"played"_s).toObject();
        if (probed.value(u"ok"_s).toBool()) { // (a machine whose Qt Multimedia has a backend)
            QVERIFY(std::abs(probed.value(u"durationMs"_s).toDouble() - 1000) <= 50);
            QVERIFY(!probed.value(u"hasVideo"_s).toBool());
        } else if (brulion::media::mediaSupported()) {
            QVERIFY(!probed.value(u"error"_s).toString().isEmpty());
            QVERIFY(!report.value(u"ok"_s).toBool());
        } else {
            QCOMPARE(played.value(u"error"_s).toString(), u"no player in this build"_s);
            QVERIFY(!report.value(u"ok"_s).toBool());
        }
        QTest::qWait(300);
        QCOMPARE(published.names().count("brulionMediaSelfTest"), 1);
        delete test;
        QVERIFY(!QFileInfo::exists(QDir(QStandardPaths::writableLocation(QStandardPaths::TempLocation))
                                           .filePath(u"brulion-media-selftest.wav"_s)));
    }

    // The AI chat (?selftest=chat): what it sent, the notifications it asked for and the failures
    // it showed — what a page's script cannot read off the canvas.
    void chatReportsWhatItDid()
    {
        auto ws = openVault({{u"journals/2026-10-14.md"_s, "- Zażółć gęślą jaźń\n"}});
        QVERIFY(ws->isOpen());
        Published published;
        brulion::diag::ChatSelfTest test(ws.get(), published.fn());
        test.start();
        QJsonObject report = published.last("brulionChatSelfTest");
        QVERIFY(report.value(u"ready"_s).toBool());
        QCOMPARE(report.value(u"sent"_s).toArray(), QJsonArray());
        QCOMPARE(report.value(u"failures"_s).toArray(), QJsonArray());

        // A message while the assistant is off: refused, and the chat says why.
        QCOMPARE(ws->chats()->send(QString(), u"Co wiesz o żółwiu?"_s, QString(), {}, QString()), QString());
        report = published.last("brulionChatSelfTest");
        QCOMPARE(report.value(u"failures"_s).toArray().size(), 1);
        QVERIFY2(report.value(u"failures"_s).toArray().at(0).toString().contains(u"assistant is off"_s),
                 QJsonDocument(report).toJson().constData());

        // A conversation written to (twice: listed once) and a notification of its answer wanted.
        const QString path = u"AI/2026-10-14 Co wiesz o żółwiu.md"_s;
        Q_EMIT ws->chats()->written(path);
        Q_EMIT ws->chats()->written(path);
        Q_EMIT ws->chats()->notificationWanted(path, u"Co wiesz o żółwiu"_s, u"Żółw stepowy żyje długo."_s, false);
        report = published.last("brulionChatSelfTest");
        QCOMPARE(report.value(u"sent"_s).toArray(), QJsonArray{path});
        QCOMPARE(report.value(u"notified"_s).toArray(),
                 (QJsonArray{QJsonObject{{u"path"_s, path},
                                         {u"title"_s, u"Co wiesz o żółwiu"_s},
                                         {u"text"_s, u"Żółw stepowy żyje długo."_s},
                                         {u"question"_s, false}}}));
        QCOMPARE(report, test.report());
    }
};

QTEST_MAIN(TestWebSelfTest)
#include "tst_webselftest.moc"
