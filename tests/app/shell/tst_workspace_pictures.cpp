// Pictures from the internet on the real Workspace (workspacepictures.cpp) with the block editor:
// nothing is fetched until allowed, "Show" and the "always" setting fetch into the device's
// cache, failures are told, "Save to notebook" stores an attachment in the vault and points
// the page at it; without asking: no private hosts, cancelled when turned off, once a session;
// the browser's data: URLs follow the cache — against a tiny HTTP server on 127.0.0.1.
#include "pagecontroller.h"
#include "qtpicturecodec.h"
#include "workspace.h"

#include "blocklistmodel.h"
#include "drawing/drawing.h"
#include "drawing/drawingfile.h"
#include "drawing/excalidrawmd.h"
#include "drawing/svgwrite.h"
#include "index/vaultindex.h"

#include "../minihttpserver.h"

#include <QBuffer>
#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QImage>
#include <QSaveFile>
#include <QSet>
#include <QSignalSpy>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QTest>
#include <QUrlQuery>

#include <functional>

using namespace Qt::StringLiterals;
using brulion::editor::PageController;
using brulion::shell::Workspace;

namespace {

QByteArray pngBytes()
{
    return QByteArray::fromBase64(
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=");
}

bool writeFile(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QSaveFile f(file);
    return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size() && f.commit();
}

/// A `width` × 1 PNG.
QByteArray pngOfWidth(int width)
{
    QImage image(width, 1, QImage::Format_RGB32);
    image.fill(Qt::red);
    QBuffer buffer;
    buffer.open(QIODevice::WriteOnly);
    image.save(&buffer, "PNG");
    return buffer.data();
}

/// The only file of the folder `dir` made a minute old (prune() drops it first), "" when there
/// is not exactly one.
QString ageOnlyFile(const QString &dir)
{
    const QStringList files = QDir(dir).entryList(QDir::Files);
    if (files.size() != 1)
        return {};
    QFile f(QDir(dir).filePath(files.first()));
    const QDateTime before = QDateTime::currentDateTime().addSecs(-60);
    if (!f.open(QIODevice::ReadWrite) || !f.setFileTime(before, QFileDevice::FileModificationTime)
        || !f.setFileTime(before, QFileDevice::FileAccessTime))
        return {};
    return f.fileName();
}

/// Treats every host as one of the internet (the server is on 127.0.0.1, a private host).
bool noPrivateHosts(const QString &)
{
    return false;
}

QVariantMap embedOf(PageController &page, int row)
{
    auto *model = page.blocks();
    const int role = model->roleNames().key("embeds");
    return model->data(model->index(row), role).toList().value(0).toMap();
}

} // namespace

class TestWorkspacePictures : public QObject {
    Q_OBJECT
    QTemporaryDir m_tmp;

private Q_SLOTS:
    // (The pictures for a model decoded and encoded as the Qt app does: platform/picturecodec.h.)
    void initTestCase() { brulion::platform::installQtPictureCodec(); }

    void showsOnlyWhenAllowedAndStoresInTheVault()
    {
        MiniHttpServer server;
        server.bodies.insert("/zdj%C4%99cia/kot.png", pngBytes());
        server.bodies.insert("/pies.png", pngBytes());
        const QString kot = server.url(u"/zdj%C4%99cia/kot.png"_s);
        const QString pies = server.url(u"/pies.png"_s);
        const QString brak = server.url(u"/brak.png"_s);
        const QString root = m_tmp.filePath(u"Notatki"_s);
        const QString note = u"- ![Mój kot](%1)\n- ![](%2)\n- ![](%3)\n"_s.arg(kot, pies, brak);
        QVERIFY(writeFile(root + u"/Zwierzęta.md"_s, note.toUtf8()));

        Workspace ws;
        ws.setWebPictureCacheDir(m_tmp.filePath(u"cache"_s));
        QVERIFY(ws.open(root, m_tmp.filePath(u"state"_s)));
        ws.finishIndexing();
        PageController page;
        page.setSaveDelay(0);
        page.setHost(&ws);
        page.setPath(u"Zwierzęta.md"_s);

        // Shown: nothing fetched.
        QCOMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ask"_s);
        QCOMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"ask"_s);
        QTest::qWait(100);
        QVERIFY(server.requests.isEmpty());

        // "Show" on one picture: fetched into the cache, a file: URL.
        page.showWebPicture(kot);
        QTRY_COMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ready"_s);
        const QUrl cached = embedOf(page, 0).value(u"url"_s).toUrl();
        QVERIFY(cached.isLocalFile());
        QVERIFY(cached.toLocalFile().startsWith(m_tmp.filePath(u"cache"_s)));
        QCOMPARE(embedOf(page, 0).value(u"width"_s).toInt(), 1);
        QCOMPARE(server.requests.size(), 1);
        QCOMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"ask"_s);

        // The "always" setting fetches nothing from this device or its network (127.0.0.1)...
        ws.setWebPicturesShown(true);
        QCOMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"ask"_s);
        QTest::qWait(100);
        QCOMPARE(server.requests.size(), 1);
        // ...but the others from the internet; a missing one fails with a sentence.
        ws.setWebPictureHostCheck(noPrivateHosts);
        page.blocks()->webPictureChanged(QString());
        QTRY_COMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"ready"_s);
        QTRY_COMPARE(embedOf(page, 2).value(u"state"_s).toString(), u"failed"_s);
        QVERIFY(embedOf(page, 2).value(u"error"_s).toString().contains(u"404"_s));
        const int requests = int(server.requests.size());
        QCOMPARE(requests, 3);
        // Failed once: not asked again on every repaint.
        page.blocks()->webPictureChanged(QString());
        QCOMPARE(embedOf(page, 2).value(u"state"_s).toString(), u"failed"_s);
        QTest::qWait(100);
        QCOMPARE(server.requests.size(), requests);
        ws.setWebPicturesShown(false);

        // "Pobierz do notatnika": an attachment of the vault, the page points at it.
        QSignalSpy done(&page, &PageController::webPicturesDownloaded);
        QCOMPARE(page.downloadWebPictures(kot), 1);
        QCOMPARE(done.size(), 1);
        QCOMPARE(done.at(0).at(0).toInt(), 1);
        QVERIFY(page.text().startsWith(u"- ![Mój kot](assets/kot.png)\n"_s));
        QFile asset(root + u"/assets/kot.png"_s);
        QVERIFY(asset.open(QIODevice::ReadOnly));
        QCOMPARE(asset.readAll(), pngBytes());
        QCOMPARE(embedOf(page, 0).value(u"web"_s).toBool(), false);
        QVERIFY(embedOf(page, 0).value(u"url"_s).toUrl().isLocalFile());
        QCOMPARE(server.requests.size(), requests); // from the cache
        QCOMPARE(ws.webPicture(pies).value(u"format"_s).toString(), u"png"_s);

        // The browser build: data: URLs, whose format the cache tells — so the picture shows.
        ws.setDataUrlAssets(true);
        page.blocks()->webPictureChanged(QString());
        QCOMPARE(embedOf(page, 1).value(u"url"_s).toUrl().scheme(), u"data"_s);
        QCOMPARE(embedOf(page, 1).value(u"format"_s).toString(), u"PNG"_s);
        QCOMPARE(embedOf(page, 1).value(u"decodable"_s).toBool(), true);
        QCOMPARE(embedOf(page, 1).value(u"width"_s).toInt(), 1);
        ws.setDataUrlAssets(false);

        // A new session finds the cached pictures (the device's cache, not the notebook's).
        Workspace other;
        other.setWebPictureCacheDir(m_tmp.filePath(u"cache"_s));
        QCOMPARE(other.webPicture(pies).value(u"state"_s).toString(), u"ready"_s);
        QCOMPARE(other.webPicture(brak).value(u"state"_s).toString(), u"ask"_s);
        QString format;
        QCOMPARE(other.webPictureData(pies, &format), pngBytes());
        QCOMPARE(format, u"png"_s);
        QCOMPARE(other.webPicture(u"ftp://example.com/a.png"_s).value(u"state"_s).toString(), u"failed"_s);
    }

    void drawingsAreSavedAndShownAgain()
    {
        // A drawing (an SVG with an embedded scene) on the real Workspace: known as a drawing, read
        // and written as bytes, its URL carrying its version (Qt's pixmap cache keys by the URL:
        // the embed shows the drawing saved again), the page's embed computed again after a save.
        const QString root = m_tmp.filePath(u"Rysunki"_s);
        brulion::drawing::Drawing d;
        QVERIFY(writeFile(root + u"/assets/Rysunek — wykład z łączności ćw. 3.svg"_s, brulion::drawing::toSvg(d)));
        QVERIFY(writeFile(root + u"/assets/logo.svg"_s, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"8\" height=\"8\"/>"));
        QVERIFY(writeFile(root + u"/Wykład.md"_s, "- ![[Rysunek — wykład z łączności ćw. 3.svg]] ![[logo.svg]]\n"));
        Workspace ws;
        QVERIFY(ws.open(root, m_tmp.filePath(u"state-drawings"_s)));
        ws.finishIndexing();
        const QString path = u"assets/Rysunek — wykład z łączności ćw. 3.svg"_s;
        QVERIFY(ws.isDrawing(path));
        QVERIFY(!ws.isDrawing(u"assets/logo.svg"_s));
        QVERIFY(!ws.isDrawing(u"Wykład.md"_s));
        QVERIFY(!ws.isDrawing(u"assets/brak.svg"_s));
        const QUrl before = ws.assetUrl(path);
        QVERIFY(before.isLocalFile());
        QVERIFY(before.query().startsWith(u"v="_s));
        QCOMPARE(QFileInfo(before.toLocalFile()).fileName(), u"Rysunek — wykład z łączności ćw. 3.svg"_s);
        QVERIFY(!ws.assetUrl(u"assets/logo.svg"_s).hasQuery()); // other pictures as they were
        // The previews: the drawing image provider, the file by its absolute path, the version and
        // the app's theme in the query.
        const QUrl light = ws.drawingUrl(path, false);
        const QUrl dark = ws.drawingUrl(path, true);
        QCOMPARE(light.scheme(), u"image"_s);
        QCOMPARE(light.host(), u"drawing"_s);
        QCOMPARE(QUrl::fromPercentEncoding(light.path(QUrl::FullyEncoded).mid(1).toLatin1()), before.toLocalFile());
        QCOMPARE(QUrlQuery(light).queryItemValue(u"v"_s), QUrlQuery(before).queryItemValue(u"v"_s));
        QCOMPARE(QUrlQuery(light).queryItemValue(u"dark"_s), u"0"_s);
        QCOMPARE(QUrlQuery(dark).queryItemValue(u"dark"_s), u"1"_s);
        QVERIFY(!light.path(QUrl::FullyEncoded).mid(1).contains(u'/')); // one segment: the path's slashes escaped
        QVERIFY(ws.drawingUrl(QString(), false).isEmpty());
        QCOMPARE(ws.readAttachment(path), brulion::drawing::toSvg(d));
        QVERIFY(ws.readAttachment(u"assets/brak.svg"_s).isEmpty());

        PageController page;
        page.setSaveDelay(0);
        page.setHost(&ws);
        page.setPath(u"Wykład.md"_s);
        QVERIFY(embedOf(page, 0).value(u"drawing"_s).toBool());
        QCOMPARE(embedOf(page, 0).value(u"width"_s).toInt(), brulion::drawing::EmptyWidth);

        // Saved again (the drawing editor): a new URL, the embed follows.
        brulion::drawing::Stroke s;
        s.id = u"kreska"_s;
        s.points = {{0, 0, 0.5}, {600, 100, 0.5}};
        d.strokes = {s};
        QSignalSpy changed(&ws, &Workspace::fileChanged);
        QTest::qWait(20); // a later modification time
        QVERIFY(ws.writeAttachment(path, brulion::drawing::toSvg(d)));
        QVERIFY(changed.size() >= 1);
        QCOMPARE(changed.first().first().toString(), path);
        QVERIFY(ws.assetUrl(path) != before);
        QCOMPARE(ws.readAttachment(path), brulion::drawing::toSvg(d));
        QTRY_VERIFY(embedOf(page, 0).value(u"width"_s).toInt() > 600);
        QCOMPARE(embedOf(page, 0).value(u"url"_s).toUrl(), ws.drawingUrl(path, false));
        QCOMPARE(embedOf(page, 0).value(u"darkUrl"_s).toUrl(), ws.drawingUrl(path, true));
        QVERIFY(ws.drawingUrl(path, false) != light);
        // Nothing to write, or nowhere: refused.
        QVERIFY(!ws.writeAttachment(path, QByteArray()));
        QVERIFY(!ws.writeAttachment(QString(), "x"));
        // Deleted on the disk before the vault noticed (Syncthing, a file manager): the drawing
        // editor's next save never writes it again, and the vault reports the deletion.
        QSignalSpy removed(&ws, &Workspace::pathRemoved);
        const QString disk = ws.assetUrl(path).toLocalFile();
        QVERIFY(QFile::remove(disk));
        QVERIFY(ws.exists(path));
        QVERIFY(!ws.writeAttachment(path, brulion::drawing::toSvg(d)));
        QVERIFY(!QFileInfo::exists(disk));
        QTRY_VERIFY(removed.contains(QVariantList{path}));
        QVERIFY(!QFileInfo::exists(disk));
    }

    void excalidrawMarkdownIsADrawing()
    {
        // Obsidian's Excalidraw plugin: `Excalidraw/Szkic ćwiczeń.excalidraw.md` embedded three
        // ways, and a plugin file without the suffix (`Plan.md`, the plugin's other naming) as a
        // page embed `![[Plan]]` — each shown as its drawing; a note stays a note.
        const auto fixture = [](const QString &name) {
            QFile f(QStringLiteral(BRULION_TEST_DATA "/drawing/") + name);
            return f.open(QIODevice::ReadOnly) ? f.readAll() : QByteArray();
        };
        const QString root = m_tmp.filePath(u"Obsidian"_s);
        const QString sketch = u"Excalidraw/Szkic ćwiczeń.excalidraw.md"_s;
        const QByteArray bytes = fixture(u"obsidian_freedraw.excalidraw.md"_s);
        QVERIFY(!bytes.isEmpty());
        QVERIFY(writeFile(root + u'/' + sketch, bytes));
        QVERIFY(writeFile(root + u"/Plan.md"_s, fixture(u"obsidian_mixed.excalidraw.md"_s)));
        QVERIFY(writeFile(root + u"/Notatka.md"_s, "# Notatka\n\nTekst ąę.\n"));
        QVERIFY(writeFile(root + u"/Wykład.md"_s,
                          "- ![[Szkic ćwiczeń.excalidraw]]\n- ![[Szkic ćwiczeń.excalidraw.md]]\n"
                          "- ![[Szkic ćwiczeń.excalidraw|Szkic]]\n- ![[Plan]]\n- ![[Notatka]]\n"));
        Workspace ws;
        QVERIFY(ws.open(root, m_tmp.filePath(u"state-obsidian"_s)));
        ws.finishIndexing();
        QVERIFY(ws.isDrawing(sketch));
        QVERIFY(ws.isDrawing(u"Plan.md"_s));
        QVERIFY(!ws.isDrawing(u"Wykład.md"_s));
        QVERIFY(!ws.isDrawing(u"Notatka.md"_s));
        QVERIFY(!ws.isDrawing(u"Brak.excalidraw.md"_s));
        // Still pages of the index: searchable, the plugin's tag lists them.
        QVERIFY(ws.index()->note(sketch));
        QVERIFY(ws.index()->note(sketch)->tags.contains(u"excalidraw"_s));
        const QRectF rect = brulion::drawing::pictureRect(*brulion::drawing::readDrawing(bytes));
        QCOMPARE(ws.drawingSize(sketch), rect.size().toSize());
        QCOMPARE(ws.pictureSize(sketch), rect.size().toSize());

        PageController page;
        page.setSaveDelay(0);
        page.setHost(&ws);
        page.setPath(u"Wykład.md"_s);
        auto *model = page.blocks();
        const int transclusionsRole = model->roleNames().key("transclusions");
        for (int row = 0; row < 4; ++row) {
            const QVariantMap embed = embedOf(page, row);
            const QString path = row == 3 ? u"Plan.md"_s : sketch;
            QVERIFY2(embed.value(u"drawing"_s).toBool(), qPrintable(u"row %1"_s.arg(row)));
            QVERIFY(embed.value(u"image"_s).toBool());
            QCOMPARE(embed.value(u"path"_s).toString(), path);
            QCOMPARE(embed.value(u"url"_s).toUrl(), ws.drawingUrl(path, false));
            QCOMPARE(embed.value(u"darkUrl"_s).toUrl(), ws.drawingUrl(path, true));
            QCOMPARE(QSize(embed.value(u"width"_s).toInt(), embed.value(u"height"_s).toInt()), ws.drawingSize(path));
            QVERIFY(model->data(model->index(row), transclusionsRole).toList().isEmpty());
        }
        QCOMPARE(embedOf(page, 2).value(u"alt"_s).toString(), u"Szkic"_s);
        // The plugin's pasted picture (its "## Embedded Files") named in the preview's URL, its link
        // resolved here; missing: none.
        const auto pictures = [](const QUrl &url) {
            return QUrlQuery(url.query()).allQueryItemValues(u"f"_s, QUrl::FullyDecoded);
        };
        QVERIFY(pictures(ws.drawingUrl(u"Plan.md"_s, false)).isEmpty());
        QVERIFY(pictures(ws.drawingUrl(sketch, false)).isEmpty()); // (it has none)
        const QString pasted = root + u"/Załączniki/Pasted Image 20261028143205.png"_s;
        QVERIFY(writeFile(pasted, pngBytes()));
        QTRY_COMPARE(pictures(ws.drawingUrl(u"Plan.md"_s, false)),
                     QStringList{u"a1b2c3d4e5f60718:"_s + QFileInfo(pasted).absoluteFilePath()});
        // A note embedded: a page, as before.
        QVERIFY(embedOf(page, 4).isEmpty());
        QCOMPARE(model->data(model->index(4), transclusionsRole).toList().size(), 1);

        // Saved again (the drawing editor): the embeds follow — a new version, a wider drawing.
        const std::optional<brulion::drawing::DrawingFile> file = brulion::drawing::readDrawingFile(bytes);
        QVERIFY(file);
        brulion::drawing::Drawing wider = file->drawing;
        brulion::drawing::Stroke s;
        s.id = u"daleko"_s;
        s.points = {{1500, 300, 0.5}, {1600, 320, 0.5}};
        wider.strokes.append(s);
        const QByteArray written = brulion::drawing::writeDrawingFile(*file, wider, 1761700000000);
        const QUrl before = ws.drawingUrl(sketch, false);
        QTest::qWait(20); // a later modification time
        QVERIFY(ws.writeAttachment(sketch, written));
        QCOMPARE(ws.readAttachment(sketch), written);
        QTRY_VERIFY(embedOf(page, 0).value(u"width"_s).toInt() > rect.width() + 900);
        QVERIFY(embedOf(page, 0).value(u"url"_s).toUrl() != before);
        QVERIFY(ws.isDrawing(sketch));
        // The index still has it as a page with the plugin's tag (its text entries searchable).
        QTRY_VERIFY(ws.index()->note(sketch) && ws.index()->note(sketch)->tags.contains(u"excalidraw"_s));
    }

    void picturesForAModel()
    {
        // brulion.ai's `images`: a picture named as the notes name it, found in the notebook, scaled
        // down and written again as a JPEG; what is no picture of the notebook is refused.
        const QString root = m_tmp.filePath(u"Model"_s);
        QImage photo(4000, 3000, QImage::Format_RGB32);
        photo.fill(QColor(30, 120, 200));
        QBuffer jpeg;
        jpeg.open(QIODevice::WriteOnly);
        QVERIFY(photo.save(&jpeg, "JPEG", 90));
        QImage icon(200, 100, QImage::Format_ARGB32);
        icon.fill(Qt::transparent);
        for (int x = 0; x < 100; ++x) {
            for (int y = 30; y < 70; ++y)
                icon.setPixelColor(x, y, QColor(220, 20, 20));
        }
        QBuffer png;
        png.open(QIODevice::WriteOnly);
        QVERIFY(icon.save(&png, "PNG"));
        QVERIFY(writeFile(root + u"/Zdjęcia/paragon żabka.jpg"_s, jpeg.data()));
        QVERIFY(writeFile(root + u"/assets/ikona.png"_s, png.data()));
        QVERIFY(writeFile(root + u"/assets/zepsuty.png"_s, "to nie jest obrazek"));
        QVERIFY(writeFile(root + u"/assets/umowa.pdf"_s, "%PDF-1.4"));
        QVERIFY(writeFile(root + u"/Zakupy.md"_s, "- ![[paragon żabka.jpg]]\n- ![](assets/ikona.png)\n"));

        Workspace ws;
        QVERIFY(ws.open(root, m_tmp.filePath(u"state-model"_s)));
        ws.finishIndexing();
        QString why;
        // By its name, as an embed names it: the photo, 1568 pixels on its longer side, a JPEG.
        std::optional<brulion::ai::Image> image = ws.aiPicture(u"paragon żabka.jpg"_s, &why);
        QVERIFY2(image, qPrintable(why));
        QCOMPARE(image->mediaType, u"image/jpeg"_s);
        QVERIFY(image->data.startsWith("\xff\xd8"));
        QImage sent = QImage::fromData(image->data);
        QCOMPARE(sent.size(), QSize(1568, 1176));
        QVERIFY(image->data.size() < jpeg.data().size());
        QVERIFY(qAbs(sent.pixelColor(700, 500).blue() - 200) < 12);
        // By its path in the notebook; a small picture keeps its size, its transparent parts white.
        image = ws.aiPicture(u"assets/ikona.png"_s, &why);
        QVERIFY2(image, qPrintable(why));
        sent = QImage::fromData(image->data);
        QCOMPARE(sent.size(), QSize(200, 100));
        QVERIFY(sent.pixelColor(150, 20).red() > 240 && sent.pixelColor(150, 20).green() > 240);
        QVERIFY(sent.pixelColor(50, 50).red() > 180 && sent.pixelColor(50, 50).green() < 90);
        QVERIFY(ws.aiPicture(u" ikona.png "_s, &why)); // by its name, spaces around it

        // Not there, not a picture, not readable as one, outside the notebook.
        const auto refused = [&](const QString &name, const QString &reason) {
            QString w;
            const bool none = !ws.aiPicture(name, &w);
            if (!none || !w.contains(reason))
                qWarning("%s: %s", qPrintable(name), qPrintable(w));
            return none && w.contains(reason);
        };
        QVERIFY(refused(u"brak.jpg"_s, u"no such picture in the notebook"_s));
        QVERIFY(refused(QString(), u"no such picture in the notebook"_s));
        QVERIFY(refused(u"umowa.pdf"_s, u"not a picture"_s));
        QVERIFY(refused(u"Zakupy"_s, u"not a picture"_s));
        QVERIFY(refused(u"assets/zepsuty.png"_s, u"cannot be read as a picture"_s));
        QVERIFY(refused(u"../state-model/x.png"_s, u"no such picture in the notebook"_s));
        QVERIFY(refused(u"/etc/hostname"_s, u"no such picture in the notebook"_s));
        // No notebook open: nothing to look in.
        Workspace closed;
        QVERIFY(!closed.aiPicture(u"ikona.png"_s, &why));
        QCOMPARE(why, u"no notebook is open"_s);
    }

    void automaticFetchesLimits();
    void browserDataUrlsFollowTheCache();
    void browserNetworkErrorsNameTheBrowsersLimits_data();
    void browserNetworkErrorsNameTheBrowsersLimits();
};

void TestWorkspacePictures::automaticFetchesLimits()
{
    MiniHttpServer server;
    server.bodies.insert("/a.png", pngBytes());
    server.bodies.insert("/b.png", pngBytes());
    QString note = u"- ![](%1)\n- ![](%2)\n"_s.arg(server.url(u"/a.png"_s),
                                                   server.url(u"/a.png"_s).replace(u"http:"_s, u"HTTP:"_s));
    QStringList slow;
    for (int i = 0; i < 5; ++i) {
        server.stalled.insert("/wolny-" + QByteArray::number(i) + ".png");
        slow.append(server.url(u"/wolny-%1.png"_s.arg(i)));
        note += u"- ![Żółw %1](%2)\n"_s.arg(i).arg(slow.last());
    }
    const QString b = server.url(u"/b.png"_s);
    note += u"- ![](%1)\n"_s.arg(b);
    const QString root = m_tmp.filePath(u"Automat"_s);
    QVERIFY(writeFile(root + u"/Strona.md"_s, note.toUtf8()));
    Workspace ws;
    ws.setWebPictureCacheDir(m_tmp.filePath(u"cache-automat"_s));
    ws.setWebPictureHostCheck(noPrivateHosts);
    QVERIFY(ws.open(root, m_tmp.filePath(u"state-automat"_s)));
    ws.finishIndexing();
    PageController page;
    page.setSaveDelay(0);
    page.setHost(&ws);
    page.setPath(u"Strona.md"_s);
    ws.setWebPicturesShown(true);

    // Two spellings of one URL: one request, both told when it ends.
    QCOMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"loading"_s);
    QCOMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"loading"_s);
    QTRY_COMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ready"_s);
    QTRY_COMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"ready"_s);
    QCOMPARE(server.requests.count("/a.png"), 1);

    // Turned off while fetching: what it started stops, "Show" goes on.
    for (int row = 2; row < 7; ++row)
        QCOMPARE(embedOf(page, row).value(u"state"_s).toString(), u"loading"_s);
    QCOMPARE(embedOf(page, 7).value(u"state"_s).toString(), u"loading"_s); // queued behind them
    page.showWebPicture(b);
    QTRY_COMPARE(server.requests.size(), 1 + 4); // 4 at once
    ws.setWebPicturesShown(false);
    for (int row = 2; row < 7; ++row)
        QCOMPARE(embedOf(page, row).value(u"state"_s).toString(), u"ask"_s);
    QTRY_COMPARE(embedOf(page, 7).value(u"state"_s).toString(), u"ready"_s);
    QTest::qWait(100);
    QVERIFY(!server.requests.contains("/wolny-4.png")); // the queued one never sent
    QCOMPARE(server.requests.size(), 1 + 4 + 1);

    // Fetched without asking and dropped by the cache since: waits for "Show" (no new request
    // on every repaint).
    const QString cached = embedOf(page, 0).value(u"url"_s).toUrl().toLocalFile();
    QVERIFY(QFile::remove(cached));
    ws.setWebPicturesShown(true);
    QCOMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ask"_s);
    QTest::qWait(100);
    QCOMPARE(server.requests.count("/a.png"), 1);
    page.showWebPicture(server.url(u"/a.png"_s));
    QTRY_COMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ready"_s);
    QCOMPARE(server.requests.count("/a.png"), 2);
    ws.setWebPicturesShown(false);
}

void TestWorkspacePictures::browserDataUrlsFollowTheCache()
{
    MiniHttpServer server;
    server.bodies.insert("/jeden.png", pngOfWidth(1));
    server.bodies.insert("/dwa.png", pngOfWidth(1));
    const QString jeden = server.url(u"/jeden.png"_s);
    const QString dwa = server.url(u"/dwa.png"_s);
    const QString root = m_tmp.filePath(u"Przeglądarka"_s);
    QVERIFY(writeFile(root + u"/Strona.md"_s, u"- ![](%1)\n- ![](%2)\n"_s.arg(jeden, dwa).toUtf8()));
    const QString cacheDir = m_tmp.filePath(u"cache-web"_s);
    Workspace ws;
    ws.setWebPictureCacheDir(cacheDir);
    // Room for one picture only.
    ws.setWebPictureCacheBytes(std::max(pngOfWidth(1).size(), pngOfWidth(3).size()) + 10);
    QVERIFY(ws.open(root, m_tmp.filePath(u"state-web"_s)));
    ws.finishIndexing();
    ws.setDataUrlAssets(true);
    PageController page;
    page.setSaveDelay(0);
    page.setHost(&ws);
    page.setPath(u"Strona.md"_s);

    page.showWebPicture(jeden);
    QTRY_COMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ready"_s);
    const QUrl first = embedOf(page, 0).value(u"url"_s).toUrl();
    QCOMPARE(first.scheme(), u"data"_s);
    QCOMPARE(embedOf(page, 0).value(u"width"_s).toInt(), 1);
    QVERIFY(!ageOnlyFile(cacheDir).isEmpty());
    // The second picture pushes the first out of the cache — and its data: URL out of memory.
    page.showWebPicture(dwa);
    QTRY_COMPARE(embedOf(page, 1).value(u"state"_s).toString(), u"ready"_s);
    QVERIFY(!ageOnlyFile(cacheDir).isEmpty()); // only the second's file is left
    // The first fetched again, now another picture: shown as it is now, not as it was. Its row
    // is not read until the fetch ends (a read while it is missing would forget it as well).
    server.bodies.insert("/jeden.png", pngOfWidth(3));
    QSignalSpy changed(&ws, &Workspace::webPictureChanged);
    page.showWebPicture(jeden);
    changed.clear(); // "loading"
    QTRY_COMPARE(changed.size(), 1);
    QCOMPARE(changed.at(0).at(0).toString(), jeden);
    QCOMPARE(server.requests.count("/jeden.png"), 2);
    QCOMPARE(embedOf(page, 0).value(u"state"_s).toString(), u"ready"_s);
    QVERIFY(embedOf(page, 0).value(u"url"_s).toUrl() != first);
    QCOMPARE(embedOf(page, 0).value(u"width"_s).toInt(), 3);
}

void TestWorkspacePictures::browserNetworkErrorsNameTheBrowsersLimits_data()
{
    QTest::addColumn<QString>("pageScheme");
    QTest::addColumn<QString>("expected");
    QTest::newRow("the app") << QString() << u"No connection to 127.0.0.1."_s;
    QTest::newRow("a page over http: CORS") << u"http"_s << u"(CORS)"_s;
    QTest::newRow("a page over https: mixed content") << u"https"_s << u"over http:// into a page opened over https://"_s;
}

void TestWorkspacePictures::browserNetworkErrorsNameTheBrowsersLimits()
{
    // A browser tells a page no reason for a failed request: Brulion names what it forbids.
    QFETCH(QString, pageScheme);
    QFETCH(QString, expected);
    quint16 port = 0;
    {
        QTcpServer closed;
        QVERIFY(closed.listen(QHostAddress::LocalHost));
        port = closed.serverPort();
    }
    const QString url = u"http://127.0.0.1:%1/%C5%82%C4%85ka.png"_s.arg(port);
    Workspace ws;
    ws.setWebPictureCacheDir(m_tmp.filePath(u"cache-cors"_s));
    ws.setWebPageScheme(pageScheme);
    QSignalSpy changed(&ws, &Workspace::webPictureChanged);
    ws.loadWebPicture(url);
    QTRY_COMPARE(ws.webPicture(url).value(u"state"_s).toString(), u"failed"_s);
    const QString error = ws.webPicture(url).value(u"error"_s).toString();
    QVERIFY2(error.contains(expected), qPrintable(error));
    if (!pageScheme.isEmpty())
        QVERIFY2(error.contains(u"Save the picture in the notebook in the app"_s), qPrintable(error));
}

QTEST_MAIN(TestWorkspacePictures)
#include "tst_workspace_pictures.moc"
