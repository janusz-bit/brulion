// The drawing editor's paper and committed elements drawn by Atrament
// (src/app/views/atrament/drawingpaperview.h; docs/ATRAMENT.md "Views of the notebook", Drawings): a
// drawing of a rectangle, a filled ellipse, a freehand line and a text on lined paper loaded into a
// DrawingCanvas of 800 × 600, drawn by DrawingCanvas's own renderer (render(): the QPainter cache) and
// by Atrament on its layer (layerElsewhere) — the same picture; the canvas transparent then, the
// layer following the camera.
#include "drawingcanvas.h"
#include "drawingpaperview.h"

#include "drawing/drawing.h"
#include "drawing/palette.h"
#include "drawing/svgwrite.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QFile>
#include <QIODevice>
#include <QGuiApplication>
#include <QImage>
#include <QPainter>
#include <QTest>

#include <cmath>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::drawingview::DrawingCanvas;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        return f;
    }();
    return fonts;
}

QByteArray drawingFile(brulion::drawing::Background background = brulion::drawing::Background::Lines,
                       const QString &paper = {})
{
    using namespace brulion::drawing;
    Drawing d;
    d.background = background;
    if (!paper.isEmpty())
        d.paper = paper;
    Stroke r;
    r.type = ElementType::Rectangle;
    r.id = u"prostokat"_s;
    r.box = QRectF(100, 100, 200, 100);
    r.color = u"#e03131"_s;
    r.width = 4;
    Stroke e = r;
    e.type = ElementType::Ellipse;
    e.id = u"elipsa"_s;
    e.box = QRectF(400, 100, 100, 100);
    e.color = u"#1f2430"_s;
    e.width = 2;
    e.fill = u"#a5d8ff"_s;
    Stroke line;
    line.type = ElementType::Freedraw;
    line.id = u"linia"_s;
    line.color = u"#1971c2"_s;
    line.width = 2;
    for (int i = 0; i <= 20; ++i)
        line.points.append(StrokePoint{100.0 + i * 15, 420 + 30 * std::sin(i / 3.0), 0.5});
    Stroke t;
    t.type = ElementType::Text;
    t.id = u"napis"_s;
    t.box = QRectF(100, 260, 140, 41.4);
    t.text = u"Zażółć"_s;
    t.originalText = t.text;
    t.fontSize = 36;
    t.lineHeight = 1.15;
    t.color = u"#1f2430"_s;
    d.strokes = {r, e, line, t};
    return toSvg(d);
}

struct Harness {
    DrawingCanvas canvas;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<DrawingPaperView> view;

    explicit Harness(const QByteArray &file = drawingFile())
        : tw(platform->newWindow({800, 600}, 1))
    {
        canvas.setSize(QSizeF(800, 600));
        if (!canvas.load(file).isEmpty())
            qWarning("the drawing did not load");
    }
    // DrawingCanvas's own picture (its QPainter cache and paper).
    QImage reference()
    {
        QImage image(800, 600, QImage::Format_ARGB32_Premultiplied);
        image.fill(Qt::transparent);
        QPainter p(&image);
        canvas.render(&p, QSizeF(800, 600));
        return image;
    }
    void open(const DrawingPaperLook &look = {})
    {
        canvas.setLayerElsewhere(true);
        view = app.newEntity<DrawingPaperView>(&canvas);
        view.update(app, [&look](DrawingPaperView &v, at::Context<DrawingPaperView> &cx) { v.setLook(look, cx); });
        app.openWindow(tw, view);
        tw.settle();
    }
    const DrawingPaperView &drawn()
    {
        tw.settle();
        return view.read(app);
    }
    // How many pixels differ from `ref` by more than `tolerance` in a channel.
    int differing(const QImage &ref, int tolerance)
    {
        tw.settle();
        int n = 0;
        for (int y = 0; y < 600; ++y)
            for (int x = 0; x < 800; ++x) {
                const QColor a = ref.pixelColor(x, y);
                const at::Pixel b = tw.pixel(x, y);
                if (std::abs(a.red() - b.r) > tolerance || std::abs(a.green() - b.g) > tolerance
                    || std::abs(a.blue() - b.b) > tolerance)
                    ++n;
            }
        return n;
    }
};

} // namespace

class TestAtramentDrawingPaper : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void vectorPaths();
    void rulesAndPixelBoxes();
    void excalidrawShapesOnAGrid();
    void darkBackdrop();
    void noRulesFarOut();
    void samePictureAsTheCanvas();
    void canvasTransparentOverTheLayer();
    void followsTheCamera();
    void hiddenWhileEdited();
    void newLookPaperOnTheGround_data();
    void newLookPaperOnTheGround();
    void newLookFromItsMap();
};

void TestAtramentDrawingPaper::vectorPaths()
{
    QPainterPath p;
    p.moveTo(0, 0);
    p.lineTo(10, 0);
    p.cubicTo(20, 0, 20, 10, 10, 10);
    p.closeSubpath();
    const at::VectorPath v = vectorPathOf(p);
    QCOMPARE(v.bounds(), at::Rect::fromXYWH(0, 0, 20, 10));
}

void TestAtramentDrawingPaper::rulesAndPixelBoxes()
{
    QCOMPARE(ruleOffsets(-10, 70, 32), (std::vector<double>{0, 32, 64}));
    QVERIFY(ruleOffsets(50, 60, 32).empty());
    QVERIFY(ruleOffsets(0, 1e9, 1).empty()); // (over 10 000)
    QCOMPARE(pixelBox(QRectF(10.3, 20.7, 5.1, 4.2), 1), QRectF(10, 20, 6, 5));
    QCOMPARE(pixelBox(QRectF(10.3, 20.7, 5.1, 4.2), 2), QRectF(10, 20.5, 5.5, 4.5));
}

// Excalidraw's shapes (tests/data/drawing/excalidraw_shapes.svg: hatching, dots and dashes, arrows
// and their heads, a turned rectangle, text, a picture) on grid paper: the same picture as the
// canvas's own.
void TestAtramentDrawingPaper::excalidrawShapesOnAGrid()
{
    QFile file(QStringLiteral(BRULION_SOURCE_DIR "/tests/data/drawing/excalidraw_shapes.svg"));
    QVERIFY(file.open(QIODevice::ReadOnly));
    Harness h(file.readAll());
    h.canvas.setBackground(u"grid"_s);
    const QImage ref = h.reference();
    h.open();
    QVERIFY(h.drawn().elementsDrawn() > 5);
    QVERIFY(h.drawn().rulesDrawn() > 20); // (both ways)
    // (Measured: 433 pixels apart — thin hatching's and dots' smoothing; a part missing is more.)
    const int off = h.differing(ref, 48);
    QVERIFY2(off < 650, qPrintable(QString::number(off)));
}

// A slide under the ink (tests/data/drawing/backdrop.svg) in the dark theme: its "document dark" twin
// as the canvas shows it.
void TestAtramentDrawingPaper::darkBackdrop()
{
    QFile file(QStringLiteral(BRULION_SOURCE_DIR "/tests/data/drawing/backdrop.svg"));
    QVERIFY(file.open(QIODevice::ReadOnly));
    Harness h(file.readAll());
    h.canvas.setAppDark(true);
    const QImage ref = h.reference();
    h.open();
    const int off = h.differing(ref, 48);
    QVERIFY2(off < 800 * 600 / 200, qPrintable(QString::number(off)));
}

// Zoomed far out: no rules closer than 6 px (the paper's colour alone).
void TestAtramentDrawingPaper::noRulesFarOut()
{
    Harness h;
    h.open();
    QVERIFY(h.drawn().rulesDrawn() > 0);
    h.canvas.zoomBy(0.15, 400, 300);
    QCOMPARE(h.drawn().rulesDrawn(), 0);
}

// The canvas's cached picture and Atrament's layer: the same pixels but for a few of the edges'
// smoothing (off by more than 48 in a channel).
void TestAtramentDrawingPaper::samePictureAsTheCanvas()
{
    Harness h;
    const QImage ref = h.reference();
    h.open();
    QCOMPARE(h.drawn().elementsDrawn(), 4);
    QVERIFY(h.drawn().rulesDrawn() > 5); // (lined paper)
    // (Measured: 5 pixels apart.)
    const int off = h.differing(ref, 48);
    QVERIFY2(off < 50, qPrintable(QString::number(off)));
    // The rectangle's red where the canvas has it.
    const QPoint edge = h.canvas.toItem(QPointF(200, 100)).toPoint();
    const at::Pixel red = h.tw.pixel(edge.x(), edge.y());
    QVERIFY(red.r > 180 && red.g < 120);
}

// On the layer, the canvas paints no paper or element of its own: transparent.
void TestAtramentDrawingPaper::canvasTransparentOverTheLayer()
{
    Harness h;
    h.canvas.setLayerElsewhere(true);
    const QImage own = h.reference();
    QCOMPARE(own.pixelColor(700, 550).alpha(), 0);
    const QPoint edge = h.canvas.toItem(QPointF(200, 100)).toPoint();
    QCOMPARE(own.pixelColor(edge).alpha(), 0);
}

// The camera moved (the canvas zoomed): the elements where the canvas puts them now.
void TestAtramentDrawingPaper::followsTheCamera()
{
    Harness h;
    h.open();
    const at::Rect before = *h.drawn().partBounds(0, DrawingPaperView::Part::Element);
    h.canvas.zoomBy(1.5, 400, 300);
    const at::Rect after = *h.drawn().partBounds(0, DrawingPaperView::Part::Element);
    QVERIFY(std::abs(after.width() - before.width() * 1.5f) < 1);
    const QPointF corner = h.canvas.toItem(QPointF(100, 100));
    QVERIFY(std::abs(after.left() - float(corner.x())) < 6); // (the prepared bounds: the stroke's width around)
}

// An element deleted: gone from the layer at once (the canvas tells layerChanged).
void TestAtramentDrawingPaper::hiddenWhileEdited()
{
    Harness h;
    h.open();
    QVERIFY(h.drawn().partBounds(3, DrawingPaperView::Part::Element).has_value());
    h.canvas.setTool(u"select"_s);
    h.canvas.select({u"napis"_s});
    h.canvas.deleteSelection();
    QCOMPARE(h.drawn().elementsDrawn(), 3);
}

// The new look (DrawingPaperLook::newLook): the default white paper shown in the app's own light
// or dark takes the page's ground (Theme.bg: true black at night, cool paper by day), the rules
// following it; a paper of the drawing's own colour, or a drawing shown in the other theme than
// the app's, as before.
void TestAtramentDrawingPaper::newLookPaperOnTheGround_data()
{
    QTest::addColumn<bool>("appDark");
    QTest::addColumn<QString>("paper");
    QTest::addColumn<QString>("theme");
    QTest::addColumn<QString>("ground");
    QTest::addColumn<QString>("shown");
    QTest::newRow("night, white paper") << true << u"#ffffff"_s << u"auto"_s << u"#000000"_s << u"#000000"_s;
    QTest::newRow("day, white paper") << false << u"#ffffff"_s << u"auto"_s << u"#fbfcfd"_s << u"#fbfcfd"_s;
    QTest::newRow("night, see-through paper") << true << u"transparent"_s << u"auto"_s << u"#000000"_s << u"#000000"_s;
    QTest::newRow("night, its own paper") << true << u"#fff3bf"_s << u"auto"_s << u"#000000"_s
                                          << QColor(brulion::drawing::displayPaper(u"#fff3bf", true)).name();
    QTest::newRow("a light drawing at night") << true << u"#ffffff"_s << u"light"_s << u"#000000"_s << u"#ffffff"_s;
    QTest::newRow("a dark drawing by day") << false << u"#ffffff"_s << u"dark"_s << u"#fbfcfd"_s
                                           << QColor(brulion::drawing::displayPaper(u"#ffffff", true)).name();
}

void TestAtramentDrawingPaper::newLookPaperOnTheGround()
{
    QFETCH(bool, appDark);
    QFETCH(QString, paper);
    QFETCH(QString, theme);
    QFETCH(QString, ground);
    QFETCH(QString, shown);
    Harness h(drawingFile(brulion::drawing::Background::Plain, paper));
    h.canvas.setAppDark(appDark);
    h.canvas.setTheme(theme);
    DrawingPaperLook look;
    look.newLook = true;
    look.dark = appDark;
    const QColor g(ground);
    look.ground = at::rgb(uint32_t(g.rgb() & 0xffffff));
    h.open(look);
    const at::Pixel p = h.tw.pixel(780, 580);
    QCOMPARE(QColor(p.r, p.g, p.b).name(), shown);
}

// Lined paper on the night's ground: its rules as the dark theme's (not the ground's colour); the
// old look (newLook off) the same picture as the canvas's whatever the other fields say.
void TestAtramentDrawingPaper::newLookFromItsMap()
{
    const DrawingPaperLook look = DrawingPaperLook::fromMap(
            {{u"newLook"_s, true}, {u"dark"_s, true}, {u"ground"_s, QColor(u"#000000"_s)}});
    QVERIFY(look.newLook && look.dark);
    QCOMPARE(look.ground, at::rgb(0x000000));
    QVERIFY(!DrawingPaperLook::fromMap({}).newLook);

    Harness lined;
    lined.canvas.setAppDark(true);
    lined.open(look);
    QVERIFY(lined.drawn().rulesDrawn() > 5);
    int rules = 0;
    for (int y = 0; y < 600; ++y) {
        const at::Pixel p = lined.tw.pixel(780, y);
        if (QColor(p.r, p.g, p.b).name() == QColor(brulion::drawing::displayRule(true)).name())
            ++rules;
        else
            QCOMPARE(QColor(p.r, p.g, p.b).name(), u"#000000"_s);
    }
    QVERIFY(rules > 5);

    // By day: the rule multiplied into the cool paper.
    Harness day;
    DrawingPaperLook light = look;
    light.dark = false;
    light.ground = at::rgb(0xfbfcfd);
    day.open(light);
    const QString dayRule = QColor(brulion::drawing::displayRule(false, u"#fbfcfd")).name();
    int dayRules = 0;
    for (int y = 0; y < 600; ++y) {
        const at::Pixel p = day.tw.pixel(780, y);
        dayRules += QColor(p.r, p.g, p.b).name() == dayRule ? 1 : 0;
    }
    QVERIFY(dayRules > 5);

    Harness old;
    DrawingPaperLook off = look;
    off.newLook = false;
    const QImage ref = old.reference();
    old.open(off);
    QVERIFY(old.differing(ref, 48) < 50);
}

QTEST_MAIN(TestAtramentDrawingPaper)
#include "tst_atrament_drawingpaper.moc"
