// Pictures, files, embedded blocks and query results in the block editor drawn by Atrament
// (src/app/editor/atrament/mediarows.cpp, queryrows.cpp, picturecache.h; docs/ATRAMENT.md "The
// block editor in Atrament (M2)", step 5): a page of a PageController over FakeEditorHost — its
// attachments written into the host's files — drawn headless on Atrament's test platform with the
// CPU renderer. A picture's row as tall before its picture is decoded as after, its pixels drawn, its
// alt text for screen readers, a click opening it and a click beside it editing the block, the
// memory held while shown, chips of other files, a PDF's thumbnail, the kinds Atrament does not draw
// staying the QML delegate's; embedded blocks in their frame with links and a working task box;
// a query's results with their task boxes, links and items opening.
#include "animatedgif.h"
#include "blocklistmodel.h"
#include "fakeeditorhost.h"
#include "mediarows_p.h"
#include "mediasource.h"
#include "pagecontroller.h"
#include "pageview.h"
#include "picturecache.h"
#include "qtpicturecodec.h"
#include "queryresultmodel.h"
#include "text/fonts.h"
#include "ui/testplatform.h"
#include "viewresultmodel.h"

#include <QBuffer>
#include <QImage>
#include <QImageWriter>
#include <QMutex>
#include <QThread>
#include <QTest>

#include <array>
#include <functional>
#include <memory>

using namespace brulion;
using namespace brulion::editor;
using namespace brulion::editor::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

const QString PagePath = u"Notatki/Media.md"_s;

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "BrulionEmoji.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

QByteArray png(int w, int h, QColor colour)
{
    QImage image(w, h, QImage::Format_ARGB32);
    image.fill(colour);
    QByteArray bytes;
    QBuffer buffer(&bytes);
    buffer.open(QIODevice::WriteOnly);
    QImageWriter(&buffer, "png").write(image);
    return bytes;
}

constexpr unsigned AllKinds = PageView::Pictures | PageView::Files | PageView::Transclusions | PageView::Queries
                              | PageView::Sounds;

// Drawings' previews from the test's image provider (the app's: image://drawing/…, DrawingImageProvider).
struct TestHost : FakeEditorHost {
    QUrl drawingUrl(const QString &path, bool dark) const override
    {
        return QUrl(u"image://testdrawing/"_s + path + (dark ? u"?dark=1"_s : u"?dark=0"_s));
    }
};

struct Harness {
    TestHost host;
    PageController controller;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PageView> page;
    std::shared_ptr<PictureCache> cache = std::make_shared<PictureCache>();

    // `setup` puts the attachments and other pages into the host before the page loads.
    Harness(const QString &content, const std::function<void(FakeEditorHost &)> &setup, at::Size size = {600, 700},
            unsigned kinds = AllKinds)
        : tw(platform->newWindow(size, 1))
    {
        setup(host);
        host.setFile(PagePath, content);
        host.setNow(u"2026-11-27 10:00"_s); // the calendar views run in the host at its clock
        controller.setNow(u"2026-11-27 10:00"_s);
        controller.setSaveDelay(1000000); // saved by the tests only
        controller.setHost(&host);
        controller.setPath(PagePath);
        page = app.newEntity<PageView>(controller.blocks());
        page.update(app, [this, kinds](PageView &v, at::Context<PageView> &cx) {
            v.setController(&controller, cx);
            v.setPictureCache(cache, cx);
            v.setDrawsMedia(kinds, PageView::MediaLook{}, cx);
        });
        app.openWindow(tw, page);
        tw.settle();
    }
    BlockListModel *model() const { return controller.blocks(); }
    const PageView &view() { return page.read(app); }
    at::Window &window() { return *app.windows().front(); }
    // The picture frames of row `row` in the last frame.
    std::vector<PageView::PictureFrame> frames(int row)
    {
        std::vector<PageView::PictureFrame> out;
        for (const PageView::PictureFrame &f : view().pictureFrames())
            if (f.row == row)
                out.push_back(f);
        return out;
    }
    // Spins the event loop (the decodes come back through it) and draws what they asked for.
    bool waitDecoded(int row, int count = 1)
    {
        for (int i = 0; i < 500; ++i) {
            QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
            tw.settle();
            const auto f = frames(row);
            if (int(f.size()) >= count
                && std::all_of(f.begin(), f.end(), [](const PageView::PictureFrame &p) { return p.decoded; }))
                return true;
            QTest::qWait(5);
        }
        return false;
    }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
};

void noSetup(FakeEditorHost &) { }

// The app's player as the tests see it: what the cards asked of it, in order.
struct FakeMedia : MediaSource {
    bool canPlay = true;
    State player;
    QHash<QString, Info> infos;
    QStringList calls;
    std::shared_ptr<at::ImageData> frame;
    bool available() const override { return canPlay; }
    State state() const override { return player; }
    Info info(const QString &path) override { return infos.value(path); }
    QHash<QString, double> left; // where a file was left
    double positionOf(const QString &path) const override { return left.value(path); }
    QString timeText(double ms, double) const override
    {
        const int s = int(ms / 1000);
        return u"%1:%2"_s.arg(s / 60).arg(s % 60, 2, 10, u'0');
    }
    QString rateText(double rate) const override { return QString::number(rate) + u"×"_s; }
    void toggle(const QString &path, double start, double end) override
    {
        calls.append(u"toggle %1 %2 %3"_s.arg(path).arg(start).arg(end));
    }
    void seek(const QString &path, double ms, double end) override
    {
        calls.append(u"seek %1 %2 %3"_s.arg(path).arg(qRound(ms)).arg(end));
    }
    void cycleRate() override { calls.append(u"rate"_s); }
    void addView(const QString &path) override { calls.append(u"view+ "_s + path); }
    void removeView(const QString &path) override { calls.append(u"view- "_s + path); }
    void showVideo(const QString &path, bool shown) override { calls.append(u"video %1 %2"_s.arg(path).arg(shown)); }
    std::shared_ptr<const at::ImageData> videoFrame() const override { return frame; }
    void changed() { tellChanged(); }
};


} // namespace

class TestAtramentMedia : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // (Pictures the Qt app's codec decodes — animations, SVG beyond Atrament's subset, any plugin's
    // format: platform/picturecodec.h, as main.cpp installs it.)
    void initTestCase() { brulion::platform::installQtPictureCodec(); }

    void audioCardDrawnAndPlayed();
    void videoCardPosterAndScreen();
    void nothingPlaysHere();
    void cardFollowsThePlayer();
    void lengthsAndSeeking();
    void cardsToldOncePerFile();
    void longNameOnOneLine();
    void databaseTableDrawn();
    void databaseListDrawn();
    void databaseGalleryDrawn();
    void databaseBoardDrawn();
    void databaseCalendarDrawn();
    void baseBlockDrawn();
    void pictureKeepsItsSizeAndIsDrawn();
    void pictureNamedForScreenReaders();
    void pictureClickOpensBesideEdits();
    void widePictureFitsTheColumn();
    void heldWhileShown();
    void undecodablePictureNamesItsFormat();
    void foreignKindsStayTheDelegates();
    void fileChipsAndPdfThumbnails();
    void pdfBeingDrawnOrFailed();
    void pdfTileShapes_data();
    void pdfTileShapes();
    void pdfCaption_data();
    void pdfCaption();
    void editedRowKeepsItsPictures();
    void transclusionDrawnWithLinksAndTasks();
    void queryResultsDrawn();
    void queryEditedIsTheDelegates();
    void queryResultEndsWithAnEllipsis();
    void selectedBandIsOnePiece();
    void linkMenusInEmbedsAndResults();
    void animatedPictureAnimatesOnScreen();
    void spinnerWhileAPictureLoads();
    void webPictureNotShownYet();
    void drawingFromItsProvider();
};

void TestAtramentMedia::pictureKeepsItsSizeAndIsDrawn()
{
    QString path;
    Harness h(u"Łąka o świcie:\n\n![[łąka.png]]\n\nKoniec.\n"_s,
              [&path](FakeEditorHost &host) { path = host.saveAttachment(u"łąka.png"_s, png(400, 300, QColor(220, 20, 30))); });
    QCOMPARE(path, u"assets/łąka.png"_s);
    QVERIFY(h.view().drawsRow(1));
    QVERIFY(h.view().foreignRows().empty());
    // Before its pixels: the frame of the file's size (400 × 300, from its header).
    auto f = h.frames(1);
    QCOMPARE(int(f.size()), 1);
    QVERIFY(!f[0].decoded);
    QCOMPARE(f[0].bounds.width(), 400.0f);
    QCOMPARE(f[0].bounds.height(), 300.0f);
    const at::Rect before = f[0].bounds;
    const float rowBefore = h.view().rowBounds(1)->height();
    const float below = h.view().rowBounds(2)->top();
    // Decoded on a worker thread, then drawn: nothing moved.
    QVERIFY(h.waitDecoded(1));
    f = h.frames(1);
    QCOMPARE(f[0].bounds.left(), before.left());
    QCOMPARE(f[0].bounds.top(), before.top());
    QCOMPARE(f[0].bounds.height(), before.height());
    QCOMPARE(h.view().rowBounds(1)->height(), rowBefore);
    QCOMPARE(h.view().rowBounds(2)->top(), below);
    // Its pixels, in the frame (decoded at the frame's side: 448 px steps, never enlarged).
    const at::Pixel p = h.tw.pixel(int(before.center().x), int(before.center().y));
    QVERIFY2(p.r > 200 && p.g < 50 && p.b < 60, qPrintable(u"%1 %2 %3"_s.arg(p.r).arg(p.g).arg(p.b)));
    QCOMPARE(h.cache->count(), 1);
    QCOMPARE(h.cache->bytes(), qint64(400 * 300 * 4));
}

void TestAtramentMedia::pictureNamedForScreenReaders()
{
    Harness h(u"- Ogród ![Kwitnąca jabłoń w sadzie](assets/jabłoń.png)\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"jabłoń.png"_s, png(120, 90, Qt::darkGreen)); });
    QVERIFY(h.view().drawsRow(0));
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const at::AccessibilityNode *image = h.node(at::Role::Image, u"Kwitnąca jabłoń");
    QVERIFY2(image, qPrintable(str(h.window().accessibilityTree().dump())));
    // The row's text is read too (its picture below it).
    QVERIFY(str(h.window().accessibilityTree().dump()).contains(u"Ogród"_s));
}

void TestAtramentMedia::pictureClickOpensBesideEdits()
{
    Harness h(u"![[żaba.png]]\n\nDalej.\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"żaba.png"_s, png(200, 100, Qt::green)); });
    int clickedRow = -1;
    QVariantMap clicked;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onEmbedClick = [&](int row, const QVariantMap &embed) {
            clickedRow = row;
            clicked = embed;
        };
    });
    const auto f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    // On the picture: the embed, as EmbedView's clicked(target) (the editor opens the viewer).
    h.tw.simulateClick(f[0].bounds.center());
    QCOMPARE(clickedRow, 0);
    QCOMPARE(clicked.value(u"target"_s).toString(), u"żaba.png"_s);
    QCOMPARE(h.controller.editingRow(), -1);
    // Beside it: the block is edited (BlockDelegate.editOnTap(-1)), its text with the picture under it.
    h.tw.simulateClick({f[0].bounds.right() + 60, f[0].bounds.center().y});
    QCOMPARE(h.controller.editingRow(), 0);
    QVERIFY(h.view().input());
    QCOMPARE(str(h.view().input()->read(h.app).text()), u"![[żaba.png]]"_s);
    QCOMPARE(int(h.frames(0).size()), 1);
}

void TestAtramentMedia::widePictureFitsTheColumn()
{
    // 1600 × 400 in a 600 px window: as wide as the column (from the text's edge), its shape kept.
    Harness h(u"![[panorama.png]]\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"panorama.png"_s, png(1600, 400, Qt::blue)); });
    auto f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    const float column = 600 - f[0].bounds.left();
    QVERIFY2(std::abs(f[0].bounds.width() - column) < 1, qPrintable(QString::number(f[0].bounds.width())));
    QVERIFY2(std::abs(f[0].bounds.height() - column / 4) < 1.5f, qPrintable(QString::number(f[0].bounds.height())));
    // A tall one: at most 420 px high.
    Harness tall(u"![[wieża.png]]\n"_s,
                 [](FakeEditorHost &host) { host.saveAttachment(u"wieża.png"_s, png(300, 900, Qt::gray)); });
    f = tall.frames(0);
    QCOMPARE(f[0].bounds.height(), 420.0f);
    QCOMPARE(f[0].bounds.width(), 140.0f);
    // Decoded for the frame, not the file: 140 × 420 shown, 2048 not needed.
    QVERIFY(tall.waitDecoded(0));
    QVERIFY(tall.cache->bytes() <= qint64(160 * 448 * 4));
}

void TestAtramentMedia::heldWhileShown()
{
    // A budget smaller than a screenful: the pictures shown stay (no decode in every frame), those
    // scrolled away go.
    QString content;
    for (int k = 0; k < 6; ++k)
        content += u"![[zdjęcie%1.png]]\n\n"_s.arg(k);
    Harness h(content, [](FakeEditorHost &host) {
        for (int k = 0; k < 6; ++k)
            host.saveAttachment(u"zdjęcie%1.png"_s.arg(k), png(200, 200, QColor(10 * k, 100, 200)));
    });
    h.cache->setBudget(200 * 200 * 4);
    // Every picture in view decoded (a few of them: more than the budget holds).
    std::vector<int> shownRows;
    for (const PageView::PictureFrame &f : h.view().pictureFrames())
        shownRows.push_back(f.row);
    QVERIFY(shownRows.size() >= 2);
    for (const int row : shownRows)
        QVERIFY(h.waitDecoded(row));
    const qint64 shown = h.cache->bytes();
    QCOMPARE(shown, qint64(shownRows.size()) * 200 * 200 * 4); // over the budget: held
    // Settled: nothing decoded again.
    h.tw.settle();
    QCoreApplication::processEvents();
    h.tw.settle();
    QCOMPARE(h.cache->pending(), 0);
    QCOMPARE(h.cache->bytes(), shown);
    // Scrolled to the end: the first pictures are let go of and trimmed as the next ones come.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &c) {
        v.handle().scrollToRow(5, at::ListPosition::End);
        c.notify();
    });
    h.tw.settle();
    QVERIFY(h.waitDecoded(5));
    h.tw.settle();
    QVERIFY(h.waitDecoded(5));
    QVERIFY(!h.cache->contains(u"file:assets/zdjęcie0.png"_s));
}

void TestAtramentMedia::undecodablePictureNamesItsFormat()
{
    Harness h(u"![[mapa.webp]]\n"_s, [](FakeEditorHost &host) {
        host.setUndecodablePictureFormats({u"WEBP"_s});
        host.saveAttachment(u"mapa.webp"_s, QByteArray("RIFF....WEBP"));
    });
    // Drawn: its frame (320 × 180, no size known) says what it is.
    QVERIFY(h.view().drawsRow(0));
    const auto f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    QCOMPARE(f[0].bounds.width(), 320.0f);
    QCOMPARE(f[0].bounds.height(), 180.0f);
    QCOMPARE(h.cache->pending(), 0); // (nothing to decode)
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    QVERIFY(h.node(at::Role::Image, u"mapa.webp"));
}

void TestAtramentMedia::foreignKindsStayTheDelegates()
{
    // A recording (a player): the QML delegate's row, text included — and not Atrament's to edit.
    // (A picture from the internet not shown yet is Atrament's: webPictureNotShownYet.)
    Harness h(u"- Nagranie ![[Nagranie łąki.m4a]]\n- ![](https://example.com/kot.jpg)\n- Zwykły punkt\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"Nagranie łąki.m4a"_s, QByteArray("ftyp")); });
    QVERIFY(!h.view().drawsRow(0));
    QVERIFY(h.view().drawsRow(1));
    QVERIFY(h.view().drawsRow(2));
    QVERIFY(!h.view().editsRow(0));
    QVERIFY(h.view().editsRow(1));
    QVERIFY(h.view().editsRow(2));
    const std::vector<std::size_t> foreign = h.view().foreignRows();
    QCOMPARE(foreign, (std::vector<std::size_t>{0}));
    // Switched off: a picture's row is the delegate's as before.
    Harness off(u"![[łąka.png]]\n"_s,
                [](FakeEditorHost &host) { host.saveAttachment(u"łąka.png"_s, png(40, 40, Qt::red)); }, {600, 400},
                PageView::Files | PageView::Transclusions | PageView::Queries);
    QVERIFY(!off.view().drawsRow(0));
    QVERIFY(!off.view().editsRow(0));
}

void TestAtramentMedia::fileChipsAndPdfThumbnails()
{
    QString thumb;
    Harness h(u"- Umowa ![[umowa najmu.docx]]\n- Wykład ![[wykład.pdf#page=3]]\n"_s, [&thumb](FakeEditorHost &host) {
        host.saveAttachment(u"umowa najmu.docx"_s, QByteArray("PK"));
        host.saveAttachment(u"wykład.pdf"_s, QByteArray("%PDF-1.7"));
        const QString picture = host.saveAttachment(u"strona.png"_s, png(212, 300, Qt::white));
        thumb = host.assetUrl(picture).toString();
        host.setPdfViewable(true);
        host.setPdfThumbnail(u"assets/wykład.pdf"_s,
                             QVariantMap{{u"state"_s, u"ready"_s},
                                         {u"url"_s, QUrl(thumb)},
                                         {u"width"_s, 212},
                                         {u"height"_s, 300},
                                         {u"pages"_s, 12},
                                         {u"pageWidth"_s, 595.0},
                                         {u"pageHeight"_s, 842.0}});
    });
    QVERIFY(h.view().drawsRow(0));
    QVERIFY(h.view().drawsRow(1));
    QVariantMap clicked;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onEmbedClick = [&](int, const QVariantMap &embed) { clicked = embed; };
    });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    // The file's chip: a button named by the file.
    const at::AccessibilityNode *chip = h.node(at::Role::Button, u"umowa najmu.docx");
    QVERIFY2(chip, qPrintable(str(h.window().accessibilityTree().dump())));
    h.tw.simulateClick(chip->bounds.center());
    QCOMPARE(clicked.value(u"target"_s).toString(), u"umowa najmu.docx"_s);
    // The PDF's page: A4's shape at 297 px wide, its thumbnail drawn, a click opens page 3.
    auto f = h.frames(1);
    QCOMPARE(int(f.size()), 1);
    QCOMPARE(f[0].bounds.width(), 297.0f);
    QVERIFY2(std::abs(f[0].bounds.height() - 297 * 842.0f / 595) < 1.5f, qPrintable(QString::number(f[0].bounds.height())));
    QVERIFY(h.waitDecoded(1));
    const at::AccessibilityNode *pdf = h.node(at::Role::Button, u"wykład.pdf");
    QVERIFY(pdf);
    h.tw.simulateClick(h.frames(1)[0].bounds.center());
    QVERIFY(clicked.value(u"pdf"_s).toBool());
    QCOMPARE(clicked.value(u"page"_s).toInt(), 3);
}

// A PDF's page while its thumbnail is drawn: the tile in the page's shape (A4's until the PDF says)
// with the spinner turning; a PDF that cannot be shown: the tile with a lock and the reason
// (PdfEmbedTile's), its button named with the reason; a thumbnail that arrives: drawn. The row
// stays Atrament's throughout (before, a QML delegate while drawing and after a failure).
void TestAtramentMedia::pdfBeingDrawnOrFailed()
{
    Harness h(u"- Wykład ![[wykład.pdf]]\n"_s, [](FakeEditorHost &host) {
        host.saveAttachment(u"wykład.pdf"_s, QByteArray("%PDF-1.7"));
        host.setPdfViewable(true);
    });
    QVERIFY(h.view().drawsRow(0));
    auto f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    QCOMPARE(f[0].bounds.width(), 297.0f);
    QVERIFY2(std::abs(f[0].bounds.height() - 297 * 1.414f) < 1.5f, qPrintable(QString::number(f[0].bounds.height())));
    QVERIFY(f[0].loading);
    QVERIFY(!f[0].decoded);
    const std::uint64_t before = h.window().frameCount();
    h.tw.advance(std::chrono::milliseconds(100));
    QVERIFY(h.window().frameCount() > before); // the spinner turns

    h.host.setPdfThumbnail(u"assets/wykład.pdf"_s,
                           QVariantMap{{u"state"_s, u"failed"_s}, {u"error"_s, u"PDF chroniony hasłem"_s}, {u"locked"_s, true}});
    h.tw.settle();
    QVERIFY(h.view().drawsRow(0));
    f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    QVERIFY(!f[0].loading);
    QVERIFY(!f[0].decoded);
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const at::AccessibilityNode *tile = h.node(at::Role::Button, u"wykład.pdf");
    QVERIFY2(tile, qPrintable(str(h.window().accessibilityTree().dump())));
    QVERIFY2(tile->name.find(u"PDF chroniony hasłem") != std::u16string_view::npos, qPrintable(str(tile->name)));
    // Nothing turns: no frame is asked for.
    h.tw.advance(std::chrono::milliseconds(100));
    const std::uint64_t settled = h.window().frameCount();
    h.tw.advance(std::chrono::milliseconds(200));
    QCOMPARE(h.window().frameCount(), settled);
    // The reason is drawn (its glyphs on the white page, in PdfEmbedTile's grey).
    int grey = 0;
    const at::Rect page = h.frames(0)[0].bounds;
    for (int y = int(page.top()) + 4; y < int(page.bottom()) - 4; ++y)
        for (int x = int(page.left()) + 4; x < int(page.right()) - 4; ++x)
            grey += h.tw.pixel(x, y).r < 200 ? 1 : 0;
    QVERIFY2(grey > 100, qPrintable(QString::number(grey)));

    const QString picture = h.host.saveAttachment(u"strona.png"_s, png(212, 300, Qt::white));
    h.host.setPdfThumbnail(u"assets/wykład.pdf"_s,
                           QVariantMap{{u"state"_s, u"ready"_s},
                                       {u"url"_s, h.host.assetUrl(picture)},
                                       {u"width"_s, 212},
                                       {u"height"_s, 300},
                                       {u"pages"_s, 12},
                                       {u"pageWidth"_s, 595.0},
                                       {u"pageHeight"_s, 842.0}});
    h.tw.settle();
    QVERIFY(h.view().drawsRow(0));
    QVERIFY(h.waitDecoded(0));
    // The page 3 px inside its frame (PdfEmbedTile's margins), the frame at the tile's top.
    const at::Rect frame = h.frames(0)[0].bounds;
    QCOMPARE(frame.top(), h.node(at::Role::Button, u"wykład.pdf")->bounds.top());
    bool drawn = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *thumbPicture = std::get_if<at::Picture>(&p); thumbPicture && frame.contains(thumbPicture->bounds.center())) {
            // (Fitted into it: the thumbnail's shape is the page's within a px.)
            QVERIFY2(std::abs(thumbPicture->bounds.left() - (frame.left() + 3)) < 0.01f
                             && thumbPicture->bounds.top() >= frame.top() + 3 - 0.01f && thumbPicture->bounds.top() <= frame.top() + 5,
                     qPrintable(u"%1,%2 in %3,%4"_s.arg(thumbPicture->bounds.left()).arg(thumbPicture->bounds.top()).arg(frame.left()).arg(frame.top())));
            drawn = true;
        }
    QVERIFY(drawn);
}

// The tile's shape: the page's size (A4 upright at 297 px, a slide at 480), else its thumbnail's,
// else A4's; never over 420 px high; a page's shape kept between 1/32 and 32.
void TestAtramentMedia::pdfTileShapes_data()
{
    QTest::addColumn<QVariantMap>("embed");
    QTest::addColumn<float>("width");
    QTest::newRow("A4") << QVariantMap{{u"pageWidth"_s, 595.0}, {u"pageHeight"_s, 842.0}} << 297.0f;
    QTest::newRow("slide") << QVariantMap{{u"pageWidth"_s, 1920.0}, {u"pageHeight"_s, 1080.0}} << 480.0f;
    QTest::newRow("thumbnail only") << QVariantMap{{u"width"_s, 300}, {u"height"_s, 212}} << 480.0f;
    QTest::newRow("nothing known") << QVariantMap{} << 297.0f;
    QTest::newRow("tall: 420 px high") << QVariantMap{{u"pageWidth"_s, 595.0}, {u"pageHeight"_s, 1000.0}} << 249.0f;
    QTest::newRow("a strip: 1/32 at most") << QVariantMap{{u"pageWidth"_s, 10.0}, {u"pageHeight"_s, 5000.0}} << 13.0f;
}

void TestAtramentMedia::pdfTileShapes()
{
    QFETCH(QVariantMap, embed);
    QFETCH(float, width);
    QCOMPARE(pdfWidth(pdfAspect(embed)), width);
}

// The caption after the name: the page count when known, the page shown when it is not the first
// (and within the count).
void TestAtramentMedia::pdfCaption_data()
{
    QTest::addColumn<int>("pages");
    QTest::addColumn<int>("page");
    QTest::addColumn<QString>("caption");
    QTest::newRow("nothing known") << 0 << 1 << QString();
    QTest::newRow("its pages") << 12 << 1 << u"· 12 page(s)"_s;
    QTest::newRow("and the page") << 12 << 3 << u"· 12 page(s) · p. 3"_s;
    QTest::newRow("the last page") << 12 << 12 << u"· 12 page(s) · p. 12"_s;
    QTest::newRow("a page past the end") << 12 << 13 << u"· 12 page(s)"_s;
    QTest::newRow("a page, no count") << 0 << 3 << u"· p. 3"_s;
}

void TestAtramentMedia::pdfCaption()
{
    QFETCH(int, pages);
    QFETCH(int, page);
    QFETCH(QString, caption);
    QCOMPARE(pdfDetails(pages, page), caption);
}

void TestAtramentMedia::editedRowKeepsItsPictures()
{
    Harness h(u"- Zdjęcie ![[pies.png]] z wakacji\n- drugi\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"pies.png"_s, png(160, 120, Qt::yellow)); });
    QVERIFY(h.view().editsRow(0));
    const float height = h.view().rowBounds(0)->height();
    h.controller.startEditing(0, 3);
    h.tw.settle();
    QCOMPARE(h.view().editedRow(), 0);
    QVERIFY(h.view().input());
    QCOMPARE(int(h.frames(0).size()), 1);
    // Typing reaches the controller; the picture stays under the field.
    h.tw.simulateTyping(u"ś");
    QCOMPARE(h.model()->editTextAt(0), u"Zdjśęcie ![[pies.png]] z wakacji"_s);
    QCOMPARE(int(h.frames(0).size()), 1);
    QVERIFY(std::abs(h.view().rowBounds(0)->height() - height) < 40);
}

void TestAtramentMedia::transclusionDrawnWithLinksAndTasks()
{
    Harness h(u"- Przepis na dziś:\n- ![[Przepisy#Zupa]]\n"_s, [](FakeEditorHost &host) {
        host.setFile(u"Przepisy.md"_s,
                     u"# Zupa\n- Pokrój marchew i [[Seler|seler]]\n- [ ] Ugotuj ziemniaki\n# Deser\n- Lody\n"_s);
    });
    QVERIFY(h.view().drawsRow(1));
    int linkRow = -1;
    QString link, linkPath;
    int linkLine = -1;
    QString opened;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onEmbeddedLink = [&](int row, const QString &l, const QString &p, int line, const QString &) {
            linkRow = row;
            link = l;
            linkPath = p;
            linkLine = line;
        };
        v.onLink = [&](int, const QString &href) { opened = href; };
    });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const QString tree = str(h.window().accessibilityTree().dump());
    // The frame named as TransclusionView's, its header a link to the section, the section's blocks.
    QVERIFY2(h.node(at::Role::Group, u"Przepisy › Zupa"), qPrintable(tree));
    QVERIFY2(tree.contains(u"Pokrój marchew"_s), qPrintable(tree));
    QVERIFY2(!tree.contains(u"Lody"_s), qPrintable(tree)); // (the next section is not embedded)
    const at::AccessibilityNode *header = h.node(at::Role::Link, u"Przepisy › Zupa");
    QVERIFY(header);
    h.tw.simulateClick(header->bounds.center());
    QVERIFY2(opened.startsWith(u"page:"_s) && opened.contains(u"Przepisy"_s), qPrintable(opened));
    // A link of the embedded text: its block's file and line go with it.
    const at::AccessibilityNode *seler = h.node(at::Role::Link, u"seler");
    QVERIFY2(seler, qPrintable(tree));
    h.tw.simulateClick(seler->bounds.center());
    QCOMPARE(linkRow, 1);
    QVERIFY2(link.contains(u"Seler"_s), qPrintable(link));
    QCOMPARE(linkPath, u"Przepisy.md"_s);
    QCOMPARE(linkLine, 1);
    // Without the embedded blocks' own hook: the page's (onLink).
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) { v.onEmbeddedLink = nullptr; });
    opened.clear();
    h.tw.simulateClick(seler->bounds.center());
    QVERIFY2(opened.contains(u"Seler"_s), qPrintable(opened));
    // Its task's box changes the task in its own file.
    const at::AccessibilityNode *box = h.node(at::Role::CheckBox, u"Ugotuj ziemniaki");
    QVERIFY2(box, qPrintable(tree));
    QVERIFY(!box->states.checked);
    h.tw.simulateClick(box->bounds.center());
    QTRY_VERIFY2(h.host.file(u"Przepisy.md"_s).contains(u"- [x] Ugotuj ziemniaki"_s), qPrintable(h.host.file(u"Przepisy.md"_s)));
}

void TestAtramentMedia::queryResultsDrawn()
{
    Harness h(u"Zakupy na weekend:\n\n```query\ntype:tasks tag:zakupy\n```\n"_s, [](FakeEditorHost &host) {
        host.setFile(u"Listy/Sklep.md"_s, u"- [ ] Kupić mleko #zakupy\n- [ ] Kupić chleb w [[Piekarnia]] #zakupy\n"
                                          u"- [ ] Zadzwonić do Łucji\n"_s);
    });
    QCOMPARE(h.model()->index(1).data(BlockListModel::ViewRole).toString(), u"query"_s);
    QVERIFY(h.view().drawsRow(1));
    QueryResultModel *results = h.view().queryResults(1);
    QVERIFY(results);
    QTRY_VERIFY(results->ready());
    h.tw.settle();
    QCOMPARE(results->itemCount(), 2);
    int answeredRow = -1;
    QVariantMap answer;
    int linkItem = -1;
    QString link;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onQueryAnswer = [&](int row, const QVariantMap &a) {
            answeredRow = row;
            answer = a;
        };
        v.onQueryLink = [&](int, int item, const QString &l, const QString &, int, const QString &) {
            linkItem = item;
            link = l;
        };
    });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const QString tree = str(h.window().accessibilityTree().dump());
    QVERIFY2(h.node(at::Role::Group, u"Query"), qPrintable(tree));
    QVERIFY2(tree.contains(u"2 task(s)"_s), qPrintable(tree));
    QVERIFY2(!tree.contains(u"Zadzwonić"_s), qPrintable(tree));
    // A result's link: the item and the link go to the host.
    const at::AccessibilityNode *bakery = h.node(at::Role::Link, u"Piekarnia");
    QVERIFY2(bakery, qPrintable(tree));
    h.tw.simulateClick(bakery->bounds.center());
    QVERIFY2(link.contains(u"Piekarnia"_s), qPrintable(link));
    QVERIFY(linkItem >= 0);
    // Without the host's hook: the model's answer to the click (QueryResultModel::activateLink).
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) { v.onQueryLink = nullptr; });
    h.tw.simulateClick(bakery->bounds.center());
    QCOMPARE(answeredRow, 1);
    // A task box: the task changes in its own file.
    const at::AccessibilityNode *milk = h.node(at::Role::CheckBox, u"Kupić mleko");
    QVERIFY2(milk, qPrintable(tree));
    h.tw.simulateClick(milk->bounds.center());
    QTRY_VERIFY2(h.host.file(u"Listy/Sklep.md"_s).contains(u"- [x] Kupić mleko"_s), qPrintable(h.host.file(u"Listy/Sklep.md"_s)));
    // A click on an item opens it (another page: the host navigates there).
    const at::AccessibilityNode *item = h.node(at::Role::ListItem, u"Kupić chleb");
    QVERIFY2(item, qPrintable(tree));
    h.tw.simulateClick({item->bounds.right() - 4, item->bounds.top() + 6});
    QCOMPARE(answeredRow, 1);
    QCOMPARE(h.host.lastRoute().value(u"path"_s).toString(), u"Listy/Sklep.md"_s);
}

void TestAtramentMedia::queryEditedIsTheDelegates()
{
    Harness h(u"Akapit.\n\n```query\ntype:tasks\n```\n"_s, noSetup);
    QVERIFY(h.view().drawsRow(1));
    QVERIFY(!h.view().editsRow(1));
    // A click on its header edits the query: the QML delegate's InlineEditor takes the row.
    h.controller.startEditing(1, -1);
    h.tw.settle();
    QVERIFY(!h.view().drawsRow(1));
    const std::vector<std::size_t> foreign = h.view().foreignRows();
    QCOMPARE(foreign, (std::vector<std::size_t>{1}));
    h.controller.stopEditing();
    h.tw.settle();
    QVERIFY(h.view().drawsRow(1));
}

void TestAtramentMedia::queryResultEndsWithAnEllipsis()
{
    // QueryBlockView's items: at most 4 lines, "…" after the fourth (BRichText's maximumLineCount).
    const QString longTask = u"Kupić mąkę, jajka, cukier, masło, drożdże, mleko, śmietanę, twaróg, rodzynki, "
                             u"migdały, cynamon, wanilię, skórkę pomarańczową, mak, orzechy laskowe, miód "
                             u"gryczany i żurawinę na świąteczne ciasta babci Żanety #zakupy"_s;
    Harness h(u"```query\ntype:tasks tag:zakupy\n```\n"_s,
              [&longTask](FakeEditorHost &host) { host.setFile(u"Listy/Święta.md"_s, u"- [ ] "_s + longTask + u"\n"_s); },
              {360, 700});
    QueryResultModel *results = h.view().queryResults(0);
    QVERIFY(results);
    QTRY_VERIFY(results->ready());
    h.tw.settle();
    QCOMPARE(results->itemCount(), 1);
    const PageView::PartText *item = nullptr;
    for (const PageView::PartText &t : h.view().partTexts())
        if (t.row == 0 && t.item == 0)
            item = &t;
    QVERIFY(item && item->handle.layout());
    const at::TextLayout *shown = item->handle.layout();
    QCOMPARE(shown->lines().size(), std::size_t(4));
    QVERIFY(shown->truncated()); // the fourth line ends with "…"
    QVERIFY(str(shown->text()).startsWith(u"Kupić mąkę, jajka"_s));
}

void TestAtramentMedia::selectedBandIsOnePiece()
{
    // BlockPartSelectionBand over the whole block: its text and the picture under it on one band.
    Harness h(u"- Zdjęcie z wakacji ![[pies.png]]\n- drugi\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"pies.png"_s, png(160, 120, Qt::yellow)); });
    QVERIFY(h.view().drawsRow(0));
    h.controller.selectRange(0, 0);
    h.tw.settle();
    const at::Color band = PageView::SelectionLook{}.band;
    std::vector<at::Quad> quads;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const at::Quad *q = std::get_if<at::Quad>(&p); q && q->background.color == band)
            quads.push_back(*q);
    QCOMPARE(quads.size(), std::size_t(1));
    const at::Rect row = *h.view().rowBounds(0);
    const auto f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    QVERIFY2(quads[0].bounds.top() <= row.top() + 1.5f && quads[0].bounds.bottom() >= f[0].bounds.bottom(),
             qPrintable(u"band %1–%2, row %3–%4, picture to %5"_s.arg(quads[0].bounds.top()).arg(quads[0].bounds.bottom())
                                .arg(row.top()).arg(row.bottom()).arg(f[0].bounds.bottom())));
}

void TestAtramentMedia::linkMenusInEmbedsAndResults()
{
    // TransclusionView's and QueryBlockView's token and link menus: a right-click or a finger held
    // on a link of an embedded block or of a query result opens its menu with its file, line and
    // Markdown (BlockEditor.openTokenMenuIn / openLinkMenu), not the block's menu; the result's
    // quiet page link has none.
    Harness h(u"- ![[Przepisy#Zupa]]\n\n```query\ntype:tasks tag:zakupy\n```\n"_s, [](FakeEditorHost &host) {
        host.setFile(u"Przepisy.md"_s, u"# Zupa\n- Pokrój marchew i [[Seler|seler]]\n"_s);
        host.setFile(u"Listy/Sklep.md"_s, u"- [ ] Kupić chleb w [[Piekarnia]] #zakupy\n"_s);
    });
    QueryResultModel *results = h.view().queryResults(1);
    QVERIFY(results);
    QTRY_VERIFY(results->ready());
    h.tw.settle();
    int blockMenus = 0;
    int heldRows = 0;
    QStringList embedded;
    QStringList queried;
    at::Point menuAt;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onBlockMenu = [&](int, at::Point) { ++blockMenus; };
        v.onLongPressRow = [&](int) { ++heldRows; };
        v.onEmbeddedLinkMenu = [&](int row, const QString &link, const QString &path, int line, const QString &raw,
                                   at::Point at) {
            embedded.append(u"%1|%2|%3|%4|%5"_s.arg(row).arg(link).arg(path).arg(line).arg(raw));
            menuAt = at;
        };
        v.onQueryLinkMenu = [&](int row, int item, const QString &link, const QString &path, int line, const QString &,
                                at::Point at) {
            queried.append(u"%1|%2|%3|%4|%5"_s.arg(row).arg(item).arg(link).arg(path).arg(line));
            menuAt = at;
        };
    });
    h.tw.settle();
    // The embedded block's link: where the self-tests find it too (linkPoint).
    const std::optional<at::Point> seler = h.view().linkPoint(0, u"Seler"_s);
    QVERIFY(seler);
    h.tw.simulateClick(*seler, at::MouseButton::Right);
    QCOMPARE(embedded.size(), 1);
    QVERIFY2(embedded[0].startsWith(u"0|"_s) && embedded[0].contains(u"Seler"_s)
                     && embedded[0].contains(u"|Przepisy.md|1|"_s) && embedded[0].endsWith(u"Pokrój marchew i [[Seler|seler]]"_s),
             qPrintable(embedded[0]));
    QCOMPARE(menuAt.x, seler->x);
    QCOMPARE(blockMenus, 0);
    // Beside it, on the embedded text: the block's menu.
    h.tw.simulateClick({seler->x - 60, seler->y}, at::MouseButton::Right);
    QCOMPARE(blockMenus, 1);
    QCOMPARE(embedded.size(), 1);
    // A finger held on it: its menu, not the touch selection mode.
    h.tw.simulateTouchDown(*seler);
    h.tw.advance(std::chrono::milliseconds(600));
    h.tw.simulateTouchUp(*seler);
    h.tw.settle();
    QCOMPARE(embedded.size(), 2);
    QCOMPARE(heldRows, 0);
    // A query result's link: its item, file and line.
    const std::optional<at::Point> bakery = h.view().linkPoint(1, u"Piekarnia"_s);
    QVERIFY(bakery);
    h.tw.simulateClick(*bakery, at::MouseButton::Right);
    QCOMPARE(queried.size(), 1);
    QVERIFY2(queried[0].startsWith(u"1|0|"_s) && queried[0].contains(u"Piekarnia"_s)
                     && queried[0].endsWith(u"|Listy/Sklep.md|0"_s),
             qPrintable(queried[0]));
    QCOMPARE(blockMenus, 1);
    // The item's page as a quiet link ("· Sklep"): no menu of its own, the block's.
    const std::optional<at::Point> page = h.view().linkPoint(1, u"open:"_s);
    QVERIFY(page);
    h.tw.simulateClick(*page, at::MouseButton::Right);
    QCOMPARE(queried.size(), 1);
    QCOMPARE(blockMenus, 2);
}

void TestAtramentMedia::animatedPictureAnimatesOnScreen()
{
    // An animated GIF plays (each frame as long as it says) while shown, waits where it was while
    // scrolled away, and goes on from there when it comes back.
    QString content = u"![[ruch.gif]]\n\n"_s;
    for (int k = 0; k < 40; ++k)
        content += u"Akapit numer %1 o łące.\n\n"_s.arg(k);
    Harness h(content, [](FakeEditorHost &host) {
        host.saveAttachment(u"ruch.gif"_s, animatedGif(60, 30, {Qt::red, Qt::green, Qt::blue}, 10));
    });
    QVERIFY(h.view().drawsRow(0));
    QVERIFY(h.waitDecoded(0));
    auto colourAt = [&h]() {
        const at::Rect b = h.frames(0).front().bounds;
        const at::Pixel p = h.tw.pixel(int(b.center().x), int(b.center().y));
        return QColor(p.r, p.g, p.b);
    };
    QCOMPARE(h.frames(0).front().frame, 0);
    QCOMPARE(colourAt(), QColor(Qt::red));
    h.tw.advance(std::chrono::milliseconds(110));
    QCOMPARE(h.frames(0).front().frame, 1);
    QCOMPARE(colourAt(), QColor(Qt::green));
    h.tw.advance(std::chrono::milliseconds(40));
    QCOMPARE(h.frames(0).front().frame, 1); // (its 100 ms are not over yet)
    // Scrolled away for a second: no frame of its own is drawn, and it waits.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &c) {
        v.handle().scrollToRow(40, at::ListPosition::End);
        c.notify();
    });
    h.tw.settle();
    QVERIFY(h.frames(0).empty());
    const std::uint64_t drawn = h.window().frameCount();
    h.tw.advance(std::chrono::milliseconds(1000));
    QVERIFY2(h.window().frameCount() - drawn < 3, qPrintable(QString::number(h.window().frameCount() - drawn)));
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &c) {
        v.handle().scrollToTop();
        c.notify();
    });
    h.tw.settle();
    QCOMPARE(h.frames(0).front().frame, 1); // where it was
    h.tw.advance(std::chrono::milliseconds(80));
    QCOMPARE(h.frames(0).front().frame, 2); // the rest of its time, then the next
    QCOMPARE(colourAt(), QColor(Qt::blue));
    h.tw.advance(std::chrono::milliseconds(100));
    QCOMPARE(h.frames(0).front().frame, 0); // looping
}

void TestAtramentMedia::spinnerWhileAPictureLoads()
{
    // BSpinner over the frame while its picture is decoded (the page drawn again as it turns).
    Harness h(u"![[łąka.png]]\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"łąka.png"_s, png(300, 200, Qt::darkGreen)); });
    auto f = h.frames(0);
    QCOMPARE(int(f.size()), 1);
    QVERIFY(!f[0].decoded);
    QVERIFY(f[0].loading);
    const std::uint64_t before = h.window().frameCount();
    h.tw.advance(std::chrono::milliseconds(100));
    QVERIFY(h.window().frameCount() > before);
    QVERIFY(h.waitDecoded(0));
    QVERIFY(!h.frames(0).front().loading);
    // Nothing turns any more: no frame is asked for (but the one the spinner's last turn asked for).
    h.tw.advance(std::chrono::milliseconds(100));
    const std::uint64_t settled = h.window().frameCount();
    h.tw.advance(std::chrono::milliseconds(200));
    QCOMPARE(h.window().frameCount(), settled);
}

void TestAtramentMedia::webPictureNotShownYet()
{
    // EmbedView's placeholder for a picture from the internet: its site, "Show" and "Save to
    // notebook"; shown when asked (a spinner while it loads), then the picture.
    const QString address = u"https://example.com/kot.png"_s;
    Harness h(u"- Kot ![Rudy kot na płocie](https://example.com/kot.png)\n"_s,
              [&address](FakeEditorHost &host) { host.setWebPicture(address, png(200, 100, Qt::red)); });
    QVERIFY(h.view().drawsRow(0));
    QList<bool> asked;
    QString target;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onWebPicture = [&](int, const QVariantMap &embed, bool save) {
            asked.append(save);
            target = embed.value(u"target"_s).toString();
        };
    });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const QString tree = str(h.window().accessibilityTree().dump());
    QVERIFY2(tree.contains(u"Picture from example.com"_s), qPrintable(tree));
    QVERIFY2(tree.contains(u"Rudy kot na płocie"_s), qPrintable(tree));
    QCOMPARE(int(h.frames(0).size()), 1);
    QVERIFY(!h.frames(0).front().loading);
    QCOMPARE(h.host.webFetches(), 0); // (nothing fetched without asking)
    const at::AccessibilityNode *show = h.node(at::Role::Button, u"Show");
    const at::AccessibilityNode *save = h.node(at::Role::Button, u"Save to notebook");
    QVERIFY2(show && save, qPrintable(tree));
    h.tw.simulateClick(save->bounds.center());
    h.tw.simulateClick(show->bounds.center());
    QCOMPARE(asked, (QList<bool>{true, false}));
    QCOMPARE(target, address);
    QCOMPARE(h.controller.editingRow(), -1);
    // Shown (what the editor does with "Show"): loading, then the picture in its frame.
    h.controller.showWebPicture(address);
    h.tw.settle();
    QVERIFY(h.frames(0).front().loading);
    QVERIFY(h.waitDecoded(0));
    const at::Rect b = h.frames(0).front().bounds;
    const at::Pixel p = h.tw.pixel(int(b.center().x), int(b.center().y));
    QVERIFY2(p.r > 200 && p.g < 50, qPrintable(u"%1 %2 %3"_s.arg(p.r).arg(p.g).arg(p.b)));
}

void TestAtramentMedia::drawingFromItsProvider()
{
    // A drawing's preview from its image provider (the app's image://drawing/…): in the theme's
    // version, at its own size (never enlarged), a click opening it.
    // The provider runs on the cache's reader thread (maybe still after the test, its state shared):
    // what it was asked for is read under a lock. The first decode is at a side before the frame is
    // measured, the frame's own follows; that one is slowed down so the test always sees the
    // preview while it is still on its way.
    struct Requests {
        QMutex lock;
        QSize last;
    };
    const auto requests = std::make_shared<Requests>();
    const auto lastRequested = [requests] {
        const QMutexLocker locked(&requests->lock);
        return requests->last;
    };
    PictureCache::setImageProvider(u"testdrawing"_s, [requests](const QString &id, QSize *size, const QSize &req) {
        if (req.width() >= 400)
            QThread::msleep(150);
        {
            const QMutexLocker locked(&requests->lock);
            requests->last = req;
        }
        if (size)
            *size = QSize(400, 200);
        QImage picture(req.width(), req.width() / 2, QImage::Format_ARGB32);
        picture.fill(id.endsWith(u"dark=1"_s) ? QColor(20, 30, 120) : QColor(30, 170, 60));
        return PictureCache::pixels(picture);
    });
    const QByteArray scene = "{\n  \"type\": \"excalidraw\",\n  \"version\": 2,\n  \"elements\": []\n}\n";
    Harness h(u"![[szkic.excalidraw]]\n"_s,
              [&scene](FakeEditorHost &host) { host.saveAttachment(u"szkic.excalidraw"_s, scene); });
    const QVariantList embeds = h.model()->index(0).data(BlockListModel::EmbedsRole).toList();
    QCOMPARE(embeds.size(), 1);
    QVERIFY(embeds.front().toMap().value(u"drawing"_s).toBool());
    QVERIFY(h.view().drawsRow(0));
    QVERIFY(h.waitDecoded(0));
    h.tw.settle();
    QVERIFY(h.waitDecoded(0));
    at::Rect b = h.frames(0).front().bounds;
    QVERIFY2(std::abs(b.width() - 400) < 3 && std::abs(b.height() - 200) < 3,
             qPrintable(u"%1 × %2"_s.arg(b.width()).arg(b.height())));
    at::Pixel p = h.tw.pixel(int(b.center().x), int(b.center().y));
    QVERIFY2(p.g > 150 && p.r < 60, qPrintable(u"%1 %2 %3"_s.arg(p.r).arg(p.g).arg(p.b)));
    // Decoded at its frame's side at last (a square: the provider fits the picture into it).
    QTRY_VERIFY2(lastRequested().width() >= 400 && lastRequested().width() == lastRequested().height(),
                 qPrintable(u"%1 × %2"_s.arg(lastRequested().width()).arg(lastRequested().height())));
    QVariantMap clicked;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onEmbedClick = [&](int, const QVariantMap &embed) { clicked = embed; };
    });
    h.tw.simulateClick(b.center());
    QVERIFY(clicked.value(u"drawing"_s).toBool());
    // The dark theme: its dark version.
    h.page.update(h.app, [](PageView &v, at::Context<PageView> &cx) {
        PageView::MediaLook look;
        look.dark = true;
        v.setDrawsMedia(AllKinds, look, cx);
    });
    h.tw.settle();
    QVERIFY(h.waitDecoded(0));
    b = h.frames(0).front().bounds;
    p = h.tw.pixel(int(b.center().x), int(b.center().y));
    QVERIFY2(p.b > 100 && p.g < 60, qPrintable(u"%1 %2 %3"_s.arg(p.r).arg(p.g).arg(p.b)));
    PictureCache::setImageProvider(u"testdrawing"_s, {});
}

// A recording embedded in a block: MediaEmbedTile's card drawn by Atrament (no foreign row) — its
// name, Play, the position and the length, the seek bar for screen readers; Play asks the player to
// play the file from its fragment; the player playing it: Pause, the bar where it is; a press on the
// bar seeks there; the speed button cycles the speed; the card shown is told to the player.
void TestAtramentMedia::audioCardDrawnAndPlayed()
{
    auto media = std::make_shared<FakeMedia>();
    Harness h(u"- Nagranie ![[Nagranie 2026-11-20 18.30.m4a]]\n"_s, [](FakeEditorHost &host) {
        host.saveAttachment(u"Nagranie 2026-11-20 18.30.m4a"_s, QByteArray("....ftypM4A "));
    });
    const QString path = h.model()->index(0).data(BlockListModel::EmbedsRole).toList().value(0).toMap().value(u"path"_s).toString();
    QVERIFY(!path.isEmpty());
    media->infos.insert(path, MediaSource::Info{u"ready"_s, 245000, false, QString(), 0, 0});
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setMediaSource(media, cx); });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    QVERIFY(h.view().drawsRow(0));
    QVERIFY2(media->calls.contains(u"view+ "_s + path), qPrintable(media->calls.join(u" | "_s)));
    const at::AccessibilityNode *play = h.node(at::Role::Button, u"Play");
    QVERIFY2(play, qPrintable(str(h.window().accessibilityTree().dump())));
    const at::AccessibilityNode *bar = h.node(at::Role::Slider, u"Position");
    QVERIFY(bar && bar->hasRange);
    QCOMPARE(bar->range.value, 0.0f);
    QVERIFY(str(h.window().accessibilityTree().dump()).contains(u"4:05"_s));
    h.tw.simulateClick(play->bounds.center());
    QCOMPARE(media->calls.last(), u"toggle %1 -1 -1"_s.arg(path));
    // Playing it, a quarter in.
    media->player = MediaSource::State{path, true, false, 61250, 245000, 1};
    media->changed();
    h.tw.settle();
    QVERIFY(h.node(at::Role::Button, u"Pause"));
    bar = h.node(at::Role::Slider, u"Position");
    QVERIFY2(std::abs(bar->range.value - 0.25f) < 0.01f, qPrintable(QString::number(bar->range.value)));
    // A press on the bar's middle: half of the length.
    h.tw.simulateClick({bar->bounds.left() + bar->bounds.width() / 2, bar->bounds.center().y});
    QVERIFY2(media->calls.contains(u"seek %1 122500 -1"_s.arg(path)), qPrintable(media->calls.join(u" | "_s)));
    const at::AccessibilityNode *rate = h.node(at::Role::Button, u"Speed");
    QVERIFY(rate);
    h.tw.simulateClick(rate->bounds.center());
    QCOMPARE(media->calls.last(), u"rate"_s);
}

// A video: its poster with the play button until it plays (a click on the picture plays it from its
// fragment, #t=83), then the player's frames while it plays; full screen and "More" asked of the
// page at the click.
void TestAtramentMedia::videoCardPosterAndScreen()
{
    auto media = std::make_shared<FakeMedia>();
    QString poster;
    Harness h(u"![](film.mp4#t=83)\n"_s, [&poster](FakeEditorHost &host) {
        host.saveAttachment(u"film.mp4"_s, QByteArray("....ftypisom"));
        poster = host.assetUrl(host.saveAttachment(u"plakat.png"_s, png(320, 180, Qt::darkCyan))).toString();
    });
    const QString path = h.model()->index(0).data(BlockListModel::EmbedsRole).toList().value(0).toMap().value(u"path"_s).toString();
    media->infos.insert(path, MediaSource::Info{u"ready"_s, 600000, true, poster, 1280, 720});
    int fullscreen = -1;
    QString menuPath;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.setMediaSource(media, cx);
        v.onMediaFullscreen = [&](int row, const QVariantMap &) { fullscreen = row; };
        v.onMediaMenu = [&](int, const QVariantMap &e, at::Point) { menuPath = e.value(u"path"_s).toString(); };
    });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    QVERIFY(h.view().drawsRow(0));
    const auto screens = h.view().mediaScreens();
    QCOMPARE(int(screens.size()), 1);
    QVERIFY2(std::abs(screens[0].bounds.width() / screens[0].bounds.height() - 16.0f / 9) < 0.02f,
             qPrintable(QString::number(screens[0].bounds.width())));
    QVERIFY(!screens[0].playing);
    // Its poster (decoded in the background) left of the play button; the screen at the card's
    // border, no padding (an audio card's is 12 px).
    const auto cyan = [&h, &screens] {
        const at::Rect b = screens[0].bounds;
        const at::Pixel p = h.tw.pixel(int(b.left() + b.width() / 8), int(b.center().y));
        return p.b > 100 && p.g > 100 && p.r < 60;
    };
    for (int i = 0; i < 400 && !cyan(); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
        QTest::qWait(5);
    }
    QVERIFY(cyan());
    const at::AccessibilityNode *card = h.node(at::Role::Group, u"film.mp4");
    QVERIFY(card);
    QCOMPARE(screens[0].bounds.left() - card->bounds.left(), 1.0f);
    h.tw.simulateClick(screens[0].bounds.center());
    QVERIFY2(media->calls.contains(u"toggle %1 83000 -1"_s.arg(path)), qPrintable(media->calls.join(u" | "_s)));
    media->player = MediaSource::State{path, true, false, 84000, 600000, 1};
    media->frame = at::ImageData::make(64, 36, std::vector<at::Pixel>(64 * 36, at::Pixel{255, 0, 0, 255}));
    media->changed();
    h.tw.settle();
    QVERIFY(h.view().mediaScreens().front().playing);
    QVERIFY2(media->calls.contains(u"video %1 1"_s.arg(path)), qPrintable(media->calls.join(u" | "_s)));
    const at::Rect s = h.view().mediaScreens().front().bounds;
    const at::Pixel red = h.tw.pixel(int(s.center().x), int(s.center().y));
    QVERIFY2(red.r > 200 && red.g < 60 && red.b < 60, qPrintable(u"%1 %2 %3"_s.arg(red.r).arg(red.g).arg(red.b)));
    h.tw.simulateClick(h.node(at::Role::Button, u"Full screen")->bounds.center());
    QCOMPARE(fullscreen, 0);
    h.tw.simulateClick(h.node(at::Role::Button, u"More")->bounds.center());
    QCOMPARE(menuPath, path);
}

// A build where nothing plays: the card names the file and offers another app.
void TestAtramentMedia::nothingPlaysHere()
{
    auto media = std::make_shared<FakeMedia>();
    media->canPlay = false;
    Harness h(u"- ![[Nagranie.m4a]]\n"_s,
              [](FakeEditorHost &host) { host.saveAttachment(u"Nagranie.m4a"_s, QByteArray("....ftypM4A ")); });
    QString opened;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) {
        v.setMediaSource(media, cx);
        v.onOpenElsewhere = [&](const QString &path) { opened = path; };
    });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    QVERIFY(h.view().drawsRow(0));
    QVERIFY(!h.node(at::Role::Button, u"Play"));
    const at::AccessibilityNode *other = h.node(at::Role::Button, u"Open in another app");
    QVERIFY2(other, qPrintable(str(h.window().accessibilityTree().dump())));
    h.tw.simulateClick(other->bounds.center());
    QVERIFY(opened.endsWith(u"Nagranie.m4a"_s));
    QVERIFY2(!media->calls.join(u" "_s).contains(u"view+"_s), qPrintable(media->calls.join(u" | "_s)));
}

// A card as the player says: a file not loaded where it was left (else its fragment's start), a
// failed one "Cannot be played here", the name shown above an audio bar (a video's is its screen);
// a video's screen 2:1 by its file, 16:9 while unknown; paused at its start its poster, with the
// play button; another file loading: no spinner here, this one loading: its spinner.
void TestAtramentMedia::cardFollowsThePlayer()
{
    auto media = std::make_shared<FakeMedia>();
    Harness h(u"- Nagranie ![[a.m4a]]\n- Film ![](b.mp4#t=83)\n"_s, [](FakeEditorHost &host) {
        host.saveAttachment(u"a.m4a"_s, QByteArray("....ftypM4A "));
        host.saveAttachment(u"b.mp4"_s, QByteArray("....ftypisom"));
    });
    const auto pathOf = [&h](int row) {
        return h.model()->index(row).data(BlockListModel::EmbedsRole).toList().value(0).toMap().value(u"path"_s).toString();
    };
    const QString a = pathOf(0), b = pathOf(1);
    media->infos.insert(a, MediaSource::Info{u"ready"_s, 245000, false, QString(), 0, 0});
    media->infos.insert(b, MediaSource::Info{u"ready"_s, 600000, true, QString(), 800, 400});
    media->left.insert(a, 30000);
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setMediaSource(media, cx); });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const auto dump = [&h] { return str(h.window().accessibilityTree().dump()); };
    QVERIFY2(dump().contains(u"text \"0:30\""_s) && dump().contains(u"text \"1:23\""_s), qPrintable(dump()));
    QVERIFY2(dump().contains(u"text \"a.m4a\""_s) && !dump().contains(u"text \"b.mp4\""_s), qPrintable(dump()));
    QVERIFY(!dump().contains(u"Cannot be played here"_s));
    QCOMPARE(int(h.view().mediaScreens().size()), 1);
    const at::Rect screen = h.view().mediaScreens().front().bounds;
    QVERIFY2(std::abs(screen.width() / screen.height() - 2.0f) < 0.02f, qPrintable(QString::number(screen.width())));
    // Loaded, paused at 0: still the poster; another file loading: no spinner on this one.
    media->player = MediaSource::State{b, false, false, 0, 600000, 1};
    media->changed();
    h.tw.settle();
    QVERIFY(!h.view().mediaScreens().front().playing);
    media->player = MediaSource::State{a, false, true, 0, 0, 1};
    media->changed();
    h.tw.settle();
    QVERIFY(!h.view().mediaScreens().front().loading);
    media->player = MediaSource::State{b, false, true, 0, 0, 1};
    media->changed();
    h.tw.settle();
    QVERIFY(h.view().mediaScreens().front().loading);
    // The file failed; a video of unknown size.
    media->player = {};
    media->infos.insert(a, MediaSource::Info{u"failed"_s, -1, false, QString(), 0, 0});
    media->infos.insert(b, MediaSource::Info{u"unknown"_s, -1, false, QString(), 0, 0});
    media->changed();
    h.tw.settle();
    QVERIFY2(dump().contains(u"Cannot be played here"_s), qPrintable(dump()));
    const at::Rect unknown = h.view().mediaScreens().front().bounds;
    QVERIFY(std::abs(unknown.width() / unknown.height() - 16.0f / 9) < 0.02f);
    for (const auto &[w, hgt] : {std::pair{0, 400}, std::pair{800, 0}}) {
        media->infos.insert(b, MediaSource::Info{u"ready"_s, 600000, true, QString(), w, hgt});
        media->changed();
        h.tw.settle();
        const at::Rect half = h.view().mediaScreens().front().bounds;
        QVERIFY2(std::abs(half.width() / half.height() - 16.0f / 9) < 0.02f, qPrintable(u"%1 × %2"_s.arg(w).arg(hgt)));
    }
    // An audio card's bar 12 px in (and the border).
    const at::AccessibilityNode *audio = h.node(at::Role::Group, u"a.m4a");
    QCOMPARE(h.node(at::Role::Button, u"Play")->bounds.left() - audio->bounds.left(), 13.0f);
}

// The length in whole seconds (61.5 s: "1:02"), none when it is 0 — no bar to seek then; the
// player's own length when it knows it, else the file's; a drag on the bar seeks as it goes.
void TestAtramentMedia::lengthsAndSeeking()
{
    auto media = std::make_shared<FakeMedia>();
    Harness h(u"- ![[a.m4a]]\n"_s, [](FakeEditorHost &host) { host.saveAttachment(u"a.m4a"_s, QByteArray("....ftypM4A ")); });
    const QString a = h.model()->index(0).data(BlockListModel::EmbedsRole).toList().value(0).toMap().value(u"path"_s).toString();
    media->infos.insert(a, MediaSource::Info{u"ready"_s, 61500, false, QString(), 0, 0});
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setMediaSource(media, cx); });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const auto dump = [&h] { return str(h.window().accessibilityTree().dump()); };
    QVERIFY2(dump().contains(u"text \"1:02\""_s), qPrintable(dump()));
    // Loaded, its length not known yet to the player: the file's.
    media->player = MediaSource::State{a, true, false, 1000, 0, 1};
    media->changed();
    h.tw.settle();
    QVERIFY2(dump().contains(u"text \"1:02\""_s), qPrintable(dump()));
    // A drag along the bar: seeks where the pointer goes.
    const at::AccessibilityNode *bar = h.node(at::Role::Slider, u"Position");
    QVERIFY(bar);
    const at::Rect r = bar->bounds;
    media->calls.clear();
    h.tw.simulateMouseDown({r.left() + r.width() / 4, r.center().y});
    h.tw.simulateMouseMove({r.left() + r.width() * 3 / 4, r.center().y}, at::MouseButton::Left);
    h.tw.simulateMouseUp({r.left() + r.width() * 3 / 4, r.center().y});
    QVERIFY2(media->calls.contains(u"seek %1 %2 -1"_s.arg(a).arg(qRound(61500 * 0.75))), qPrintable(media->calls.join(u" | "_s)));
    // A length of 0: no length shown, the bar at its start, no seek.
    media->player = {};
    media->infos.insert(a, MediaSource::Info{u"ready"_s, 0, false, QString(), 0, 0});
    media->changed();
    h.tw.settle();
    QCOMPARE(dump().count(u"text \"0:00\""_s), 1); // (where it is; no length)
    bar = h.node(at::Role::Slider, u"Position");
    QCOMPARE(bar->range.value, 0.0f);
    media->calls.clear();
    h.tw.simulateClick(bar->bounds.center());
    QVERIFY2(media->calls.isEmpty(), qPrintable(media->calls.join(u" | "_s)));
}

// A long file name stays on one line, however narrow the card.
void TestAtramentMedia::longNameOnOneLine()
{
    auto media = std::make_shared<FakeMedia>();
    Harness h(u"- ![[a.m4a]]\n- ![[Nagranie z bardzo długą nazwą pliku, której nie da się zmieścić.m4a]]\n"_s,
              [](FakeEditorHost &host) {
                  host.saveAttachment(u"a.m4a"_s, QByteArray("....ftypM4A "));
                  host.saveAttachment(u"Nagranie z bardzo długą nazwą pliku, której nie da się zmieścić.m4a"_s,
                                      QByteArray("....ftypM4A "));
              },
              {320, 700});
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setMediaSource(media, cx); });
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    const at::AccessibilityNode *shortCard = h.node(at::Role::Group, u"a.m4a");
    const at::AccessibilityNode *longCard = h.node(at::Role::Group, u"Nagranie z bardzo");
    QVERIFY(shortCard && longCard);
    QCOMPARE(longCard->bounds.height(), shortCard->bounds.height());
}

// Two cards of one file and one of another: each file told once; a block gone with its card:
// only its file told gone (and its video hidden).
void TestAtramentMedia::cardsToldOncePerFile()
{
    auto media = std::make_shared<FakeMedia>();
    Harness h(u"- ![[b.m4a]]\n- ![[a.m4a]]\n- ![[b.m4a]]\n"_s, [](FakeEditorHost &host) {
        host.saveAttachment(u"a.m4a"_s, QByteArray("....ftypM4A "));
        host.saveAttachment(u"b.m4a"_s, QByteArray("....ftypM4A "));
    });
    const auto pathOf = [&h](int row) {
        return h.model()->index(row).data(BlockListModel::EmbedsRole).toList().value(0).toMap().value(u"path"_s).toString();
    };
    const QString a = pathOf(1), b = pathOf(0);
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &cx) { v.setMediaSource(media, cx); });
    h.tw.settle();
    QCOMPARE(media->calls.count(u"view+ "_s + a), 1);
    QCOMPARE(media->calls.count(u"view+ "_s + b), 1);
    media->calls.clear();
    h.controller.deleteBlock(1);
    h.tw.settle();
    QVERIFY2(media->calls.contains(u"view- "_s + a) && media->calls.contains(u"video %1 0"_s.arg(a)),
             qPrintable(media->calls.join(u" | "_s)));
    QVERIFY2(!media->calls.contains(u"view- "_s + b), qPrintable(media->calls.join(u" | "_s)));
}

// A ```query block with `view:table` drawn by Atrament once its results are in: the columns'
// labels over the rows' cells (their text rendered: a tag a tag), a table for screen readers; a
// click on a status hands the row to the QML view (DatabaseView's menu).
void TestAtramentMedia::databaseTableDrawn()
{
    Harness h(u"Zakupy\n\n```query\ntype:tasks tag:zakupy view:table\n```\n"_s,
              [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n- [x] Chleb #zakupy\n"_s); },
              {800, 700}, AllKinds | PageView::Databases);
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    int row = -1;
    for (int r = 0; r < h.model()->rowCount(); ++r)
        if (h.model()->index(r).data(BlockListModel::ViewRole).toString() == u"query")
            row = r;
    QVERIFY(row >= 0);
    for (int i = 0; i < 300 && !h.view().drawsRow(std::size_t(row)); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    QVERIFY(h.view().drawsRow(std::size_t(row)));
    const QString dump = str(h.window().accessibilityTree().dump());
    ViewResultModel *model = h.view().databaseModel(row);
    QVERIFY2(dump.contains(u"Mleko"_s) && dump.contains(u"Chleb"_s),
             qPrintable(u"%1 rows, %2 columns: "_s.arg(model->rowCount()).arg(model->columnModel()->rowCount()) + dump));
    QVERIFY2(dump.contains(u"table"_s), qPrintable(dump));
    QVERIFY(model && model->kind() == u"table");
    QVERIFY(model->columnModel()->rowCount() > 0);
    QVERIFY(!h.view().databaseModel(-1));
    QVERIFY(!h.view().databaseModel(h.model()->rowCount()));
    QCOMPARE(h.view().databaseModel(row), model); // (kept while drawn)
    // The notebook changed: the view runs again, the new row drawn.
    h.host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n- [x] Chleb #zakupy\n- [ ] Jajka #zakupy\n"_s);
    model->refresh();
    for (int i = 0; i < 300 && !str(h.window().accessibilityTree().dump()).contains(u"Jajka"_s); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    QVERIFY2(str(h.window().accessibilityTree().dump()).contains(u"Jajka"_s), qPrintable(str(h.window().accessibilityTree().dump())));
    // A click on a cell: the table the QML view's, told the cell (its view's row and column), so
    // the cell's editing starts at once.
    int chlebRow = -1, chlebColumn = -1;
    for (int r = 0; r < model->rowCount(); ++r) {
        const QStringList cells = model->data(model->index(r), ViewResultModel::CellsRole).toStringList();
        for (int c = 0; c < cells.size(); ++c)
            if (cells[c].contains(u"Chleb"_s)) {
                chlebRow = r;
                chlebColumn = c;
            }
    }
    QVERIFY(chlebRow >= 0);
    const at::AccessibilityNode *chleb = h.node(at::Role::Cell, u"Chleb");
    QVERIFY2(chleb, qPrintable(str(h.window().accessibilityTree().dump())));
    // (Where the last frame drew it: the self-tests' click.)
    const std::optional<at::Rect> cell = h.view().databaseCellBounds(row, chlebRow, chlebColumn);
    QVERIFY(cell && cell->contains(chleb->bounds.center()));
    // (The cell's own box, as screen readers get it.)
    QCOMPARE(cell->left(), chleb->bounds.left());
    QCOMPARE(cell->top(), chleb->bounds.top());
    QCOMPARE(cell->width(), chleb->bounds.width());
    const std::optional<at::Point> middle = h.view().databaseCellPoint(row, chlebRow, chlebColumn);
    QVERIFY(middle && chleb->bounds.contains(*middle));
    QVERIFY(!h.view().databaseCellPoint(row, chlebRow, 99));
    QVERIFY(!h.view().databaseCellBounds(row, chlebRow, 99));
    QVERIFY(!h.view().databaseCellBounds(row, chlebRow, -1));
    QVERIFY(!h.view().databaseCellBounds(row, 99, 0));
    QVERIFY(!h.view().databaseCellBounds(row, -1, 0));
    // (Every row and column drawn, none beyond.)
    const int columnCount = model->columnModel()->rowCount();
    QVERIFY(h.view().databaseCellBounds(row, 0, 0));
    QVERIFY(h.view().databaseCellBounds(row, model->rowCount() - 1, columnCount - 1));
    QVERIFY(!h.view().databaseCellBounds(row, model->rowCount(), 0));
    QVERIFY(!h.view().databaseCellBounds(row, 0, columnCount));
    QVERIFY(!h.view().databaseCellBounds(0, 0, 0));
    QVERIFY(!h.view().databaseCellBounds(-1, 0, 0));
    QVERIFY(!h.view().databaseCellBounds(h.model()->rowCount(), 0, 0));
    // (Each column beside the last, as wide as the model says: DatabaseView's widths.)
    const std::optional<at::Rect> first = h.view().databaseCellBounds(row, chlebRow, 0);
    const std::optional<at::Rect> second = h.view().databaseCellBounds(row, chlebRow, 1);
    QVERIFY(first && second);
    QCOMPARE(second->left(), first->right());
    QCOMPARE(first->width(), float(model->columnWidth(0, false)));
    QCOMPARE(second->width(), float(model->columnWidth(1, false)));
    QCOMPARE(second->top(), first->top());
    QCOMPARE(second->height(), first->height());
    std::array<int, 3> asked{-1, -2, -2};
    h.page.update(h.app, [&asked](PageView &v, at::Context<PageView> &) {
        v.onDatabaseCell = [&asked](int r, int vr, int c) { asked = {r, vr, c}; };
    });
    // A task's text gets Atrament's own cursor (its edits: tst_atrament_databases), its status its
    // menu (DatabaseMenus, asked for): nothing handed to the QML view.
    h.tw.simulateClick(chleb->bounds.center());
    QCOMPARE(asked, (std::array<int, 3>{-1, -2, -2}));
    QCOMPARE(h.view().viewState().cells.cursorRow, chlebRow);
    QCOMPARE(h.view().viewState().cells.cursorColumn, chlebColumn);
    QVERIFY(h.view().drawsRow(std::size_t(row)));
    int status = -1;
    for (int c = 0; c < columnCount; ++c)
        if (model->columnType(c) == u"status")
            status = c;
    QVERIFY(status >= 0);
    const std::optional<at::Point> statusCell = h.view().databaseCellPoint(row, chlebRow, status);
    QVERIFY(statusCell);
    QStringList menus;
    h.page.update(h.app, [&menus](PageView &v, at::Context<PageView> &) {
        v.onDatabaseMenu = [&menus](int, const QString &menu, const QVariantMap &, at::Point) { menus.append(menu); };
    });
    h.tw.simulateClick(*statusCell);
    QCOMPARE(asked, (std::array<int, 3>{-1, -2, -2}));
    QCOMPARE(menus, (QStringList{u"choice"_s}));
    QVERIFY(h.view().drawsRow(std::size_t(row)));
    // A click on its header: the table sorted by it, still Atrament's, nothing handed over.
    Harness header(u"```query\ntype:tasks tag:zakupy view:table\n```\n"_s,
                   [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n"_s); }, {800, 700},
                   AllKinds | PageView::Databases);
    header.window().setAccessibilityEnabled(true);
    for (int i = 0; i < 300 && !header.view().drawsRow(0); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        header.tw.settle();
    }
    QVERIFY(header.view().drawsRow(0));
    header.tw.settle();
    QVERIFY(header.view().databaseCellBounds(0, 0, 0)); // (the view in the page's first row)
    header.page.update(header.app, [&asked](PageView &v, at::Context<PageView> &) {
        v.onDatabaseCell = [&asked](int r, int vr, int c) { asked = {r, vr, c}; };
    });
    // (A column it sorts by.)
    QAbstractItemModel *headerColumns = header.view().databaseModel(0)->columnModel();
    const QHash<int, QByteArray> headerRoles = headerColumns->roleNames();
    QString sortable;
    for (int c = 0; c < headerColumns->rowCount() && sortable.isEmpty(); ++c)
        if (!headerColumns->index(c, 0).data(headerRoles.key("sortKey")).toString().isEmpty())
            sortable = headerColumns->index(c, 0).data(headerRoles.key("label")).toString().toUpper(); // (drawn upper-case)
    QVERIFY(!sortable.isEmpty());
    const at::AccessibilityNode *label = header.node(at::Role::ColumnHeader, sortable.toStdU16String());
    QVERIFY2(label, qPrintable(str(header.window().accessibilityTree().dump())));
    header.tw.simulateClick(label->bounds.center());
    header.tw.settle();
    QCOMPARE(asked, (std::array<int, 3>{-1, -2, -2}));
    QVERIFY(header.view().drawsRow(0));
    QVERIFY2(header.model()->editTextAt(0).contains(u"sort:"_s), qPrintable(header.model()->editTextAt(0)));
    // Without Databases: the QML view's from the start.
    Harness off(u"```query\ntype:tasks tag:zakupy view:table\n```\n"_s,
                [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n"_s); });
    QVERIFY(!off.view().drawsRow(0));
}

// A `view:board`: a column per group with its cards, drawn by Atrament; a card dragged hands the
// board to the QML view (which moves cards between the columns); a click opens a card's row.
void TestAtramentMedia::databaseBoardDrawn()
{
    Harness board(u"```query\ntype:tasks tag:zakupy view:board\n```\n"_s,
                  [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n- [x] Chleb #zakupy\n"_s); },
                  {900, 700}, AllKinds | PageView::Databases);
    board.window().setAccessibilityEnabled(true);
    board.tw.settle();
    for (int i = 0; i < 300 && !board.view().drawsRow(0); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        board.tw.settle();
    }
    QVERIFY(board.view().drawsRow(0));
    ViewResultModel *model = board.view().databaseModel(0);
    QVERIFY(model->groupCount() >= 2);
    const at::AccessibilityNode *mleko = board.node(at::Role::ListItem, u"Mleko");
    const at::AccessibilityNode *chleb = board.node(at::Role::ListItem, u"Chleb");
    QVERIFY2(mleko && chleb, qPrintable(str(board.window().accessibilityTree().dump())));
    QVERIFY(std::abs(mleko->bounds.left() - chleb->bounds.left()) > 100); // (their columns side by side)
    QVERIFY(board.node(at::Role::List, model->groupLabel(0).toStdU16String()));
    board.tw.simulateClick(mleko->bounds.center());
    QVERIFY(board.host.lastRoute().value(u"path"_s).toString().endsWith(u"Lista.md"_s));
    QVERIFY(board.view().drawsRow(0));
    int asked = -1;
    board.page.update(board.app, [&asked](PageView &v, at::Context<PageView> &) { v.onDatabaseCell = [&asked](int r, int, int) { asked = r; }; });
    const at::Point from = chleb->bounds.center();
    // (A card dragged: Atrament's own drag now — tst_atrament_databases —, not the QML view's.)
    board.tw.simulateMouseDown(from);
    board.tw.simulateMouseMove({from.x + 30, from.y}, at::MouseButton::Left);
    QVERIFY(board.view().viewState().drag.moving);
    board.tw.simulateMouseUp({from.x + 30, from.y});
    QCOMPARE(asked, -1);
    QVERIFY(board.view().drawsRow(0));
}

// A `view:list`: each row's line drawn by Atrament, a list for screen readers; a click on a line
// opens its row (the model's answer to onQueryAnswer).
void TestAtramentMedia::databaseListDrawn()
{
    Harness h(u"```query\ntype:tasks tag:zakupy view:list\n```\n"_s,
              [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n- [ ] Masło #zakupy\n"_s); },
              {800, 700}, AllKinds | PageView::Databases);
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    for (int i = 0; i < 300 && !h.view().drawsRow(0); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    QVERIFY(h.view().drawsRow(0));
    const QString dump = str(h.window().accessibilityTree().dump());
    QVERIFY2(dump.contains(u"Mleko"_s) && dump.contains(u"Masło"_s) && dump.contains(u"list"_s), qPrintable(dump));
    QVariantMap answer;
    int answered = -1;
    h.page.update(h.app, [&](PageView &v, at::Context<PageView> &) {
        v.onQueryAnswer = [&](int r, const QVariantMap &a) {
            answered = r;
            answer = a;
        };
    });
    const at::AccessibilityNode *item = h.node(at::Role::ListItem, u"Mleko");
    QVERIFY2(item, qPrintable(dump));
    h.tw.simulateClick(item->bounds.center());
    QCOMPARE(answered, 0);
    // (Its page is another file: the host was asked to open it there.)
    QVERIFY2(h.host.lastRoute().value(u"path"_s).toString().endsWith(u"Lista.md"_s), qPrintable(QString::number(answer.size())));
}

// A `view:gallery`: each row a card (its cover, its headline) drawn by Atrament; a click opens it.
void TestAtramentMedia::databaseGalleryDrawn()
{
    Harness h(u"```query\ntype:tasks tag:zakupy view:gallery\n```\n"_s,
              [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy\n- [ ] Masło #zakupy\n"_s); },
              {800, 700}, AllKinds | PageView::Databases);
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    for (int i = 0; i < 300 && !h.view().drawsRow(0); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    QVERIFY(h.view().drawsRow(0));
    const QString dump = str(h.window().accessibilityTree().dump());
    QVERIFY2(dump.contains(u"Mleko"_s) && dump.contains(u"Masło"_s), qPrintable(dump));
    const at::AccessibilityNode *mleko = h.node(at::Role::ListItem, u"Mleko");
    const at::AccessibilityNode *maslo = h.node(at::Role::ListItem, u"Masło");
    QVERIFY(mleko && maslo);
    // Side by side, 200 px wide, the cover's backing over the text.
    QVERIFY(std::abs(mleko->bounds.top() - maslo->bounds.top()) < 0.6f);
    QCOMPARE(mleko->bounds.width(), 200.0f);
    int backing = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == PageView::MediaLook{}.backing && q->bounds.height() == 120)
            ++backing;
    QCOMPARE(backing, 2);
    h.tw.simulateClick(maslo->bounds.center());
    QVERIFY(h.host.lastRoute().value(u"path"_s).toString().endsWith(u"Lista.md"_s));
}

// A `view:calendar`: the month's title, its 42 days, the rows on their dates as pills drawn by
// Atrament; a pill's click opens its row, the arrows move the month, a day double-clicked opens
// the new row's field for it.
void TestAtramentMedia::databaseCalendarDrawn()
{
    Harness h(u"```query\ntype:tasks tag:zakupy view:calendar\n```\n"_s,
              [](FakeEditorHost &host) { host.setFile(u"Lista.md"_s, u"- [ ] Mleko #zakupy 📅 2026-11-27\n"_s); }, {900, 800},
              AllKinds | PageView::Databases);
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    for (int i = 0; i < 300 && !h.view().drawsRow(0); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    QVERIFY(h.view().drawsRow(0));
    ViewResultModel *model = h.view().databaseModel(0);
    const QString dump = str(h.window().accessibilityTree().dump());
    QVERIFY2(dump.contains(model->monthTitle()) && dump.contains(u"2026-11-27"_s), qPrintable(dump));
    const at::AccessibilityNode *pill = h.node(at::Role::Button, u"Mleko");
    QVERIFY2(pill, qPrintable(dump));
    h.tw.simulateClick(pill->bounds.center());
    QVERIFY(h.host.lastRoute().value(u"path"_s).toString().endsWith(u"Lista.md"_s));
    QVERIFY(h.view().drawsRow(0));
    const QString month = model->month();
    h.tw.simulateClick(h.node(at::Role::Button, u"Next month")->bounds.center());
    for (int i = 0; i < 100 && model->month() == month; ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    QVERIFY(model->month() != month);
    int asked = -1;
    h.page.update(h.app, [&asked](PageView &v, at::Context<PageView> &) { v.onDatabaseCell = [&asked](int r, int, int) { asked = r; }; });
    h.tw.settle();
    const at::AccessibilityNode *day = h.node(at::Role::Cell, model->dayDate(10).toStdU16String());
    QVERIFY(day);
    // A day double-clicked: the new row's field for it (tst_atrament_databases), nothing handed over.
    h.tw.simulateClick({day->bounds.center().x, day->bounds.bottom() - 4}, at::MouseButton::Left, {}, 2);
    h.tw.settle();
    QCOMPARE(asked, -1);
    QVERIFY(h.node(at::Role::TextInput, u"New task"));
    QVERIFY(h.view().drawsRow(0));
}

// A ```base block (Obsidian Bases) runs as a base and is drawn by Atrament as its view's table.
void TestAtramentMedia::baseBlockDrawn()
{
    Harness h(u"```base\nfilters:\n  and:\n    - file.hasTag(\"zakupy\")\nviews:\n  - type: table\n    name: Lista\n```\n"_s,
              [](FakeEditorHost &host) {
                  host.setFile(u"Mleko.md"_s, u"---\ntags: [zakupy]\n---\nMleko\n"_s);
                  host.setFile(u"Chleb.md"_s, u"---\ntags: [zakupy]\n---\nChleb\n"_s);
              },
              {800, 700}, AllKinds | PageView::Databases);
    h.window().setAccessibilityEnabled(true);
    h.tw.settle();
    for (int i = 0; i < 300 && !h.view().drawsRow(0); ++i) {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 10);
        h.tw.settle();
    }
    ViewResultModel *model = h.view().databaseModel(0);
    QVERIFY(model);
    QCOMPARE(model->language(), u"base"_s);
    QVERIFY2(h.view().drawsRow(0), qPrintable(model->error() + u" / "_s + model->kind()));
    const QString dump = str(h.window().accessibilityTree().dump());
    QVERIFY2(dump.contains(u"Mleko"_s) && dump.contains(u"Chleb"_s), qPrintable(dump));
}

QTEST_MAIN(TestAtramentMedia)
#include "tst_atrament_media.moc"
