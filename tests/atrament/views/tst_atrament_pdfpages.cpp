// The PDF viewer's pages drawn by Atrament (src/app/views/atrament/pdfpagesview.h; docs/ATRAMENT.md
// "Views of the notebook", PDF): tests/data/pdf/wyklad.pdf opened by a PdfViewModel in an 800 × 600
// view, its pages drawn headless on Atrament's test platform as ContentPdfView's Repeater draws them
// — white paper framed on the sunken background, the base picture, the search's hits, the selected
// text — where the host's viewport (the Flickable's scroll, a pinch's preview) puts them. Skipped
// where the build has no PDF renderer.
#include "pdfpagesview.h"
#include "pdfpages.h"
#include "pdfviewmodel.h"

#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QDir>
#include <QTest>

#include <cmath>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::pdfview::PdfViewModel;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace pg = brulion::views::atr::pdfgeometry;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

int channel(float v)
{
    return int(v * 255.0f + 0.5f);
}

bool near(at::Pixel p, at::Color c, int tolerance = 3)
{
    return std::abs(int(p.r) - channel(c.r)) <= tolerance && std::abs(int(p.g) - channel(c.g)) <= tolerance
           && std::abs(int(p.b) - channel(c.b)) <= tolerance;
}

struct Harness {
    std::unique_ptr<PdfViewModel> model = std::make_unique<PdfViewModel>();
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PdfPagesView> view;

    explicit Harness(bool framed = true)
        : tw(platform->newWindow({800, 600}, 1))
    {
        model->setViewportWidth(800);
        model->setViewportHeight(600);
        model->setMargin(24);
        model->setGap(12);
        model->setMaxFitWidth(1e6);
        model->setFile(QDir(QStringLiteral(BRULION_TEST_DATA)).filePath(u"pdf/wyklad.pdf"_s));
        model->setVersion(u"1"_s);
        view = app.newEntity<PdfPagesView>(model.get());
        PdfPagesLook look;
        look.background = at::rgb(0x202020);
        look.border = at::rgb(0x00c000);
        look.frame = framed;
        view.update(app, [&look](PdfPagesView &v, at::Context<PdfPagesView> &cx) { v.setLook(look, cx); });
        app.openWindow(tw, view);
        tw.settle();
    }
    const PdfPagesView &pages() { return view.read(app); }
    void settle()
    {
        QCoreApplication::processEvents();
        tw.settle();
    }
    void scrollTo(QPointF at, double scale = 1, QPointF origin = {})
    {
        model->setViewport(at.x(), at.y());
        view.update(app, [&](PdfPagesView &v, at::Context<PdfPagesView> &cx) {
            v.command(u"viewport"_s,
                      {{u"x"_s, at.x()}, {u"y"_s, at.y()}, {u"scale"_s, scale}, {u"originX"_s, origin.x()},
                       {u"originY"_s, origin.y()}},
                      cx);
        });
        settle();
    }
    at::Rect page(int n)
    {
        settle();
        const std::optional<at::Rect> r = pages().pageBounds(n);
        return r ? *r : at::Rect{};
    }
    // Something printed on the page's visible part (its picture drawn, not the blank paper): page
    // 1's text, page 2's red square.
    bool inked(int n)
    {
        settle();
        const at::Rect r = page(n);
        for (int y = std::max(0, int(r.top()) + 20); y < std::min(600, int(r.bottom()) - 20); y += 1)
            for (int x = int(r.left()) + 20; x < int(r.right()) - 20; x += 2) {
                const at::Pixel p = tw.pixel(x, y);
                if (p.r < 160 || p.g < 160 || p.b < 160)
                    return true;
            }
        return false;
    }
};

} // namespace

class TestAtramentPdfPages : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void init()
    {
        if (!brulion::platform::pdfAvailable() && !QByteArray(QTest::currentTestFunction()).startsWith("geometry"))
            QSKIP("no PDF renderer in this build");
    }
    void geometryToView();
    void geometryOnPage();
    void geometrySnapped();
    void pagesDrawnOnTheBackground();
    void scrolledAndPreviewed();
    void detailWhenZoomedIn();
    void hitsAndSelection();
    void newLookPagesUnframed();
    void lookFromItsMap();
};

void TestAtramentPdfPages::geometryToView()
{
    pg::Viewport v;
    v.scroll = QPointF(10, 100);
    QCOMPARE(v.toView(QRectF(24, 24, 752, 1000)), QRectF(14, -76, 752, 1000));
    v.scale = 2;
    v.origin = QPointF(124, 224);
    // (124, 224) stays where it was; the rest twice as far from it.
    QCOMPARE(v.toView(QRectF(124, 224, 10, 10)), QRectF(114, 124, 20, 20));
    QCOMPARE(v.toView(QRectF(24, 24, 100, 100)), QRectF(-86, -276, 200, 200));
}

void TestAtramentPdfPages::geometryOnPage()
{
    QCOMPARE(pg::onPage(QRectF(0.5, 0.25, 0.25, 0.1), QRectF(10, 20, 400, 600)), QRectF(210, 170, 100, 60));
}

void TestAtramentPdfPages::geometrySnapped()
{
    QCOMPARE(pg::snapped(QRectF(10.4, 20.6, 100.3, 50.2), 1), QRectF(10, 21, 100, 50));
    QCOMPARE(pg::snapped(QRectF(10.3, 20.6, 100, 50), 2), QRectF(10.5, 20.5, 100, 50));
}

// The first page as the Repeater's delegate: white paper at the model's rect with a 1 px frame, the
// sunken background around it, its picture (the lecture's text) drawn once rendered.
void TestAtramentPdfPages::pagesDrawnOnTheBackground()
{
    Harness h;
    QTRY_COMPARE(h.model->status(), PdfViewModel::Status::Ready);
    h.scrollTo({0, 0});
    const QRectF content = h.model->pageRect(1);
    QTRY_VERIFY(h.page(1).width() > 0);
    const at::Rect r = h.page(1);
    QCOMPARE(r.left(), float(std::round(content.x())));
    QCOMPARE(r.top(), float(std::round(content.y())));
    QCOMPARE(r.width(), float(std::round(content.width())));
    QVERIFY(near(h.tw.pixel(int(r.left()) - 4, int(r.top()) + 40), at::rgb(0x202020)));
    // Its frame: 1 px in the border colour, the paper right inside it.
    QVERIFY(near(h.tw.pixel(int(r.left()), int(r.top()) + 40), at::rgb(0x00c000)));
    QVERIFY(near(h.tw.pixel(int(r.left()) + 40, int(r.top())), at::rgb(0x00c000)));
    QVERIFY(near(h.tw.pixel(int(r.left()) + 1, int(r.top()) + 40), at::rgb(0xffffff)));
    QVERIFY(near(h.tw.pixel(int(r.left()) + 40, int(r.top()) + 1), at::rgb(0xffffff)));
    QVERIFY(near(h.tw.pixel(int(r.left()) + 4, int(r.top()) + 4), at::rgb(0xffffff)));
    QTRY_VERIFY(h.inked(1));
    QVERIFY(!h.pages().pageBounds(3)); // (far below the view)
}

// The host's scroll moves the pages; a pinch's preview scales them around its origin.
void TestAtramentPdfPages::scrolledAndPreviewed()
{
    Harness h;
    QTRY_COMPARE(h.model->status(), PdfViewModel::Status::Ready);
    const QRectF second = h.model->pageRect(2);
    h.scrollTo({0, second.top() - 50});
    QTRY_VERIFY(h.page(2).width() > 0);
    QCOMPARE(h.page(2).top(), float(std::round(50.0)));
    QTRY_VERIFY(h.inked(2));
    // Further on: the first page out of the view, its picture let go.
    h.scrollTo({0, second.top() + 100});
    QVERIFY(!h.pages().pageBounds(1));
    QVERIFY(h.pages().pageBounds(2).has_value());
    // (Page 2, a landscape slide, is short: page 3 shows under it.)
    QCOMPARE(h.pages().keptPictures(), 1 + (h.pages().pageBounds(3) ? 1 : 0));
    h.scrollTo({0, second.top() - 50});
    const QPointF origin(second.center().x(), second.top() - 50 + 300);
    h.scrollTo({0, second.top() - 50}, 2, origin);
    const at::Rect zoomed = h.page(2);
    QVERIFY(std::abs(zoomed.width() - float(second.width() * 2)) <= 1);
    QVERIFY(std::abs(zoomed.top() - float((second.top() - origin.y()) * 2 + origin.y() - (second.top() - 50))) <= 0.5f);
}

// Zoomed in (four times) and settled: the visible part's detail picture over the base picture; back
// to the fit width, none.
void TestAtramentPdfPages::detailWhenZoomedIn()
{
    Harness h;
    QTRY_COMPARE(h.model->status(), PdfViewModel::Status::Ready);
    h.scrollTo({0, 0});
    QTRY_VERIFY(h.inked(1));
    QVERIFY(!h.pages().detailDrawn(1));
    const QPointF at = h.model->setScaleAround(h.model->scale() * 4, QPointF(200, 150));
    h.scrollTo(at);
    h.model->settle();
    QTRY_VERIFY((h.settle(), h.pages().detailDrawn(1)));
    h.scrollTo(h.model->fitToWidth(QPointF(0, 0)));
    h.model->settle();
    QTRY_VERIFY((h.settle(), !h.pages().detailDrawn(1)));
}

// The search's hit framed in the accent (the current one with its border) and a selected page in
// the selection's blue, both over the page's picture.
void TestAtramentPdfPages::hitsAndSelection()
{
    if (!brulion::platform::pdfTextAvailable())
        QSKIP("no PDF text in this build");
    Harness h;
    QTRY_COMPARE(h.model->status(), PdfViewModel::Status::Ready);
    h.model->setSearchText(u"ŻÓŁW"_s);
    QTRY_VERIFY(!h.model->searching() && h.model->hitCount() == 1);
    const QRectF third = h.model->pageRect(3);
    h.scrollTo({0, third.top() - 24});
    QTRY_VERIFY(h.page(3).width() > 0);
    const QVariantMap hit = h.model->hitRects(3).first().toMap();
    const QRectF box = pg::onPage(hit.value(u"box"_s).toRectF(),
                                  QRectF(h.page(3).left(), h.page(3).top(), h.page(3).width(), h.page(3).height()));
    // Its border: the accent itself, at the hit box's edge (the box at fractions of a pixel: its
    // exact width is not checked).
    QTRY_VERIFY((h.settle(), near(h.tw.pixel(int(box.left()), int(box.center().y())), at::rgb(0x3b5bdb), 6)));

    h.model->selectAll(3);
    QTRY_VERIFY(!h.model->selectionRects(3).isEmpty());
    const QVariantMap line = h.model->selectionRects(3).first().toMap();
    const QRectF sel = pg::onPage(line.value(u"box"_s).toRectF(),
                                  QRectF(h.page(3).left(), h.page(3).top(), h.page(3).width(), h.page(3).height()));
    h.settle();
    const at::Pixel p = h.tw.pixel(int(sel.center().x()), int(sel.top()) + 1);
    QVERIFY2(p.b > p.r + 40, qPrintable(u"%1 %2 %3"_s.arg(p.r).arg(p.g).arg(p.b))); // (blue over paper or ink)
}

// The new look at night (`frame` off: DESIGN.md "The No Hairline Rule"): the page's paper to its
// edge on the background, no frame.
void TestAtramentPdfPages::newLookPagesUnframed()
{
    Harness h(false);
    QTRY_COMPARE(h.model->status(), PdfViewModel::Status::Ready);
    h.scrollTo({0, 0});
    QTRY_VERIFY(h.page(1).width() > 0);
    const at::Rect r = h.page(1);
    QVERIFY(near(h.tw.pixel(int(r.left()) - 1, int(r.top()) + 40), at::rgb(0x202020)));
    QVERIFY(near(h.tw.pixel(int(r.left()), int(r.top()) + 40), at::rgb(0xffffff)));
    QVERIFY(near(h.tw.pixel(int(r.left()) + 40, int(r.top())), at::rgb(0xffffff)));
    QVERIFY(near(h.tw.pixel(int(r.right()) - 1, int(r.top()) + 40), at::rgb(0xffffff)));
    QTRY_VERIFY(h.inked(1));
}

void TestAtramentPdfPages::lookFromItsMap()
{
    QVERIFY(PdfPagesLook::fromMap({}).frame);
    QVERIFY(!PdfPagesLook::fromMap({{u"frame"_s, false}}).frame);
    const PdfPagesLook look = PdfPagesLook::fromMap({{u"background"_s, QColor(u"#101010"_s)},
                                                     {u"border"_s, QColor(u"#303030"_s)},
                                                     {u"hit"_s, QColor(u"#ff0000"_s)}});
    QCOMPARE(look.background, at::rgb(0x101010));
    QCOMPARE(look.border, at::rgb(0x303030));
    QCOMPARE(look.hit, at::rgb(0xff0000));
    QCOMPARE(look.paper, at::rgb(0xffffff));
}

QTEST_MAIN(TestAtramentPdfPages)
#include "tst_atrament_pdfpages.moc"
