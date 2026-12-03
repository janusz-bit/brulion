// A canvas's groups and edges drawn by Atrament (src/app/views/atrament/canvasboardview.h; docs/ATRAMENT.md
// "Views of the notebook", Canvas): a JSON Canvas with a group, two cards and an edge between them
// loaded into a CanvasEditor of 800 × 600, its board drawn headless on Atrament's test platform as
// CanvasCard.qml's group frame and CanvasEdge.qml draw them — on the board's camera, an edge's
// colour, the accent while selected, the group's tint — and following the camera.
#include "canvasboardview.h"
#include "canvascards.h"
#include "canvaseditor.h"
#include "fakeeditorhost.h"
#include "qtpicturecodec.h"

#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QBuffer>
#include <QGuiApplication>
#include <QImage>
#include <QTest>

#include <cmath>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::canvasview::CanvasEditor;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace cb = brulion::views::atr::canvasboard;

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

bool near(at::Pixel p, at::Color c, int tolerance = 6)
{
    auto ch = [](float v) { return int(v * 255.0f + 0.5f); };
    return std::abs(int(p.r) - ch(c.r)) <= tolerance && std::abs(int(p.g) - ch(c.g)) <= tolerance
           && std::abs(int(p.b) - ch(c.b)) <= tolerance;
}

const char *kCanvas = R"({
  "nodes":[
    {"id":"g","type":"group","x":0,"y":0,"width":400,"height":300,"label":"Ogród","color":"4"},
    {"id":"a","type":"text","x":20,"y":40,"width":100,"height":60,"text":"Żółw"},
    {"id":"b","type":"text","x":260,"y":200,"width":100,"height":60,"text":"Jaźń"}
  ],
  "edges":[
    {"id":"e","fromNode":"a","fromSide":"right","toNode":"b","toSide":"left","color":"#ff0000"}
  ]
})";

struct Harness {
    CanvasEditor board;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<CanvasBoardView> view;

    Harness()
        : tw(platform->newWindow({800, 600}, 1))
    {
        board.setSize(QSizeF(800, 600));
        board.setAnimate(false);
        board.load(QByteArray(kCanvas));
        view = app.newEntity<CanvasBoardView>(&board);
        CanvasBoardLook look;
        look.accent = at::rgb(0x0000ff);
        look.line = at::rgb(0x00ff00);
        view.update(app, [&look](CanvasBoardView &v, at::Context<CanvasBoardView> &cx) { v.setLook(look, cx); });
        app.openWindow(tw, view);
        tw.settle();
    }
    const CanvasBoardView &drawn()
    {
        tw.settle();
        return view.read(app);
    }
    at::Point screen(double x, double y) const
    {
        const QPointF p = board.toScreen(x, y);
        return {float(p.x()), float(p.y())};
    }
};

} // namespace

class TestAtramentCanvasBoard : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // (Pictures decoded as the Qt app does: platform/picturecodec.h, installed by main.cpp.)
    void initTestCase() { brulion::platform::installQtPictureCodec(); }

    void widths();
    void snappedFrames();
    void groupAndEdgeOnTheCamera();
    void edgeSelectedInTheAccent();
    void followsTheCamera();
    void groupWithoutColour();
    void groupBackgroundPicture();
    void newLookGroupOnLayerTwo();
    void lookFromItsMap();
};

void TestAtramentCanvasBoard::widths()
{
    QCOMPARE(cb::edgeWidth(1), 2.5);
    QCOMPARE(cb::edgeWidth(0.25), 4.8); // (1.2 screen px at a quarter)
    QCOMPARE(cb::groupBorder(1, false), 1.5);
    QCOMPARE(cb::groupBorder(2, true), 1.25);
}

void TestAtramentCanvasBoard::snappedFrames()
{
    // 1.5 px from 69.2 (→ 69; inner 70.7 → 71): 2 px on the left; from 263.6 (→ 264) back to 262.1
    // (→ 262): 2; at the top 396.6 → 397 and 398.1 → 398: 1; at the bottom 523.4 → 523, 521.9 → 522: 1.
    const cb::Frame a = cb::snappedFrame(QRectF(QPointF(69.2, 396.6), QPointF(263.6, 523.4)), 1.5, 1);
    QCOMPARE(a.outer, QRectF(QPointF(69, 397), QPointF(264, 523)));
    QCOMPARE(a.left, 2.0);
    QCOMPARE(a.top, 1.0);
    QCOMPARE(a.right, 2.0);
    QCOMPARE(a.bottom, 1.0);
    // Never under a device pixel; at 2× in half pixels.
    QCOMPARE(cb::snappedFrame(QRectF(0, 0, 10, 10), 0.1, 1).left, 1.0);
    QCOMPARE(cb::snappedFrame(QRectF(0.3, 0, 10, 10), 1.5, 2).left, 1.5);
}

// The group's frame where the board puts it (its tint, preset 4, at 0.08; its border the tint), the
// edge's curve between the cards in its own red, its arrowhead at the target.
void TestAtramentCanvasBoard::groupAndEdgeOnTheCamera()
{
    Harness h;
    QCOMPARE(h.drawn().groupsDrawn(), 1);
    QCOMPARE(h.drawn().edgesDrawn(), 1);
    const at::Rect group = *h.drawn().partBounds(0, CanvasBoardView::Part::Group);
    const at::Point topLeft = h.screen(0, 0);
    // (On whole pixels, as Qt Quick places the group's Rectangle.)
    QCOMPARE(group.left(), std::round(topLeft.x));
    QCOMPARE(group.top(), std::round(topLeft.y));
    QCOMPARE(group.right(), std::round(h.screen(400, 0).x));
    QCOMPARE(group.bottom(), std::round(h.screen(0, 300).y));
    // Its border on whole pixels too: 1.5 px drawn as 2 (the group's tint, preset 4: green).
    const at::Pixel border0 = h.tw.pixel(int(group.left()), int(group.center().y));
    const at::Pixel border1 = h.tw.pixel(int(group.left()) + 1, int(group.center().y));
    QVERIFY(border0.g > 150 && border0.r < 60);
    QVERIFY(border1.g > 150 && border1.r < 60);
    QVERIFY(h.tw.pixel(int(group.left()) + 2, int(group.center().y)).r > 150);
    const at::Rect edge = *h.drawn().partBounds(0, CanvasBoardView::Part::Edge);
    QVERIFY(edge.left() >= h.screen(120, 0).x - 2 && edge.right() <= h.screen(260, 0).x + 2);
    // The curve in its red somewhere along its middle column.
    const int x = int(edge.center().x);
    bool red = false;
    for (int y = int(edge.top()); y <= int(edge.bottom()); ++y)
        red = red || near(h.tw.pixel(x, y), at::rgb(0xff0000), 40);
    QVERIFY(red);
    // Its arrowhead at the target card's left side (filled: red right at the tip).
    const at::Point tip = h.screen(260, 230);
    bool head = false;
    for (int dx = -8; dx <= 0; ++dx)
        head = head || near(h.tw.pixel(int(tip.x) + dx, int(tip.y)), at::rgb(0xff0000), 40);
    QVERIFY(head);
}

// Selected: the edge in the accent over its ring.
void TestAtramentCanvasBoard::edgeSelectedInTheAccent()
{
    Harness h;
    h.board.select({}, {u"e"_s});
    const at::Rect edge = *h.drawn().partBounds(0, CanvasBoardView::Part::Edge);
    const int x = int(edge.center().x);
    bool accent = false;
    bool red = false;
    for (int y = int(edge.top()); y <= int(edge.bottom()); ++y) {
        accent = accent || near(h.tw.pixel(x, y), at::rgb(0x0000ff), 40);
        red = red || near(h.tw.pixel(x, y), at::rgb(0xff0000), 40);
    }
    QVERIFY(accent);
    QVERIFY(!red);
    // The ring under it: 6 screen px wider than the line, in the accent at 0.4 (bluish).
    int bluish = 0;
    for (int y = int(edge.top()) - 6; y <= int(edge.bottom()) + 6; ++y) {
        const at::Pixel p = h.tw.pixel(x, y);
        bluish += p.b > p.r + 30 ? 1 : 0;
    }
    QVERIFY2(bluish >= 7, qPrintable(QString::number(bluish)));
}

// The camera moved (the board zoomed at a point): the frame where the board puts the group now.
void TestAtramentCanvasBoard::followsTheCamera()
{
    Harness h;
    const double before = h.board.zoom();
    h.board.zoomBy(2, 400, 300);
    QVERIFY(std::abs(h.board.zoom() - before) > 1e-6);
    const at::Rect group = *h.drawn().partBounds(0, CanvasBoardView::Part::Group);
    QCOMPARE(group.left(), std::round(h.screen(0, 0).x));
    QCOMPARE(group.right(), std::round(h.screen(400, 0).x));
    QCOMPARE(h.drawn().edgesDrawn(), 1); // (each frame's own)
    QCOMPARE(h.drawn().groupsDrawn(), 1);
}

// A group without a colour: the sunken background at 0.55 inside, the strong border.
void TestAtramentCanvasBoard::groupWithoutColour()
{
    Harness h;
    h.board.load(QByteArray(R"({"nodes":[{"id":"g","type":"group","x":0,"y":0,"width":400,"height":300}],"edges":[]})"));
    CanvasBoardLook look;
    look.sunken = at::rgb(0x000000);
    h.view.update(h.app, [&look](CanvasBoardView &v, at::Context<CanvasBoardView> &cx) { v.setLook(look, cx); });
    const at::Rect group = *h.drawn().partBounds(0, CanvasBoardView::Part::Group);
    const at::Pixel inside = h.tw.pixel(int(group.center().x), int(group.center().y));
    QVERIFY2(inside.r > 90 && inside.r < 140, qPrintable(QString::number(inside.r))); // (black at 0.55 over white)
}

// A group's background picture under the edges (CanvasCard.qml's Image, now Atrament's): covering
// the frame at 0.85, clipped to it.
void TestAtramentCanvasBoard::groupBackgroundPicture()
{
    editor::FakeEditorHost host;
    QImage red(64, 48, QImage::Format_RGB32);
    red.fill(Qt::red);
    QByteArray png;
    QBuffer buffer(&png);
    buffer.open(QIODevice::WriteOnly);
    red.save(&buffer, "PNG");
    const QString path = host.saveAttachment(u"tło.png"_s, png);
    canvasview::CanvasCards cards;
    cards.setHost(&host);
    Harness h;
    h.board.load(u"{\"nodes\":[{\"id\":\"g\",\"type\":\"group\",\"x\":0,\"y\":0,\"width\":400,\"height\":300,"
                 "\"background\":\"%1\"}],\"edges\":[]}"_s.arg(path).toUtf8());
    CanvasBoardLook look;
    look.cards = &cards;
    h.view.update(h.app, [&look](CanvasBoardView &v, at::Context<CanvasBoardView> &cx) { v.setLook(look, cx); });
    const auto groupCentre = [&h] {
        QCoreApplication::processEvents();
        const std::optional<at::Rect> g = h.drawn().partBounds(0, CanvasBoardView::Part::Group);
        return g ? h.tw.pixel(int(g->center().x), int(g->center().y)) : at::Pixel{};
    };
    QTRY_VERIFY(groupCentre().r > 200 && groupCentre().g < 90);
    // Clipped to the frame: nothing red just outside it.
    const at::Rect g = *h.drawn().partBounds(0, CanvasBoardView::Part::Group);
    QVERIFY(h.tw.pixel(int(g.left()) - 3, int(g.center().y)).g > 200);
}

// The new look at night (newLook, dark): a group without a colour on Layer 2 itself (the sunken
// background opaque) with no line around it — DESIGN.md "The No Hairline Rule" —, the accent's
// border while selected; a tinted group as before. By day, or off, as the old look.
void TestAtramentCanvasBoard::newLookGroupOnLayerTwo()
{
    const QByteArray plain = R"({"nodes":[{"id":"g","type":"group","x":0,"y":0,"width":400,"height":300}],"edges":[]})";
    const auto drawnWith = [&plain](bool newLook, bool dark) {
        auto h = std::make_unique<Harness>();
        h->board.load(plain);
        CanvasBoardLook look;
        look.sunken = at::rgb(0x141417);
        look.strongBorder = at::rgb(0xff00ff);
        look.newLook = newLook;
        look.dark = dark;
        h->view.update(h->app, [&look](CanvasBoardView &v, at::Context<CanvasBoardView> &cx) { v.setLook(look, cx); });
        h->drawn();
        return h;
    };
    const auto edgeOf = [](Harness &h) {
        const at::Rect g = *h.drawn().partBounds(0, CanvasBoardView::Part::Group);
        return h.tw.pixel(int(g.center().x), int(g.top()));
    };
    const auto middleOf = [](Harness &h) {
        const at::Rect g = *h.drawn().partBounds(0, CanvasBoardView::Part::Group);
        return h.tw.pixel(int(g.center().x), int(g.center().y));
    };
    auto night = drawnWith(true, true);
    const at::Pixel inside = middleOf(*night);
    QVERIFY2(inside.r == 0x14 && inside.g == 0x14 && inside.b == 0x17, qPrintable(QString::number(inside.r)));
    const at::Pixel top = edgeOf(*night);
    QVERIFY2(top.r == 0x14 && top.b == 0x17, qPrintable(u"%1 %2 %3"_s.arg(top.r).arg(top.g).arg(top.b)));
    night->board.select({u"g"_s});
    const at::Pixel selected = edgeOf(*night);
    QVERIFY2(selected.b > 200 && selected.r < 60,
             qPrintable(u"%1 %2 %3"_s.arg(selected.r).arg(selected.g).arg(selected.b)));
    // By day and in the old look: the strong border, the sunken background at 0.55.
    for (const auto &[newLook, dark] : {std::pair{true, false}, std::pair{false, true}}) {
        auto h = drawnWith(newLook, dark);
        const at::Pixel border = edgeOf(*h);
        QVERIFY2(border.r > 200 && border.b > 200 && border.g < 60,
                 qPrintable(u"%1 %2 %3"_s.arg(border.r).arg(border.g).arg(border.b)));
        QVERIFY(middleOf(*h).r > 0x14);
    }
}

void TestAtramentCanvasBoard::lookFromItsMap()
{
    QVERIFY(CanvasBoardLook::fromMap({{u"newLook"_s, true}}).newLook);
    QVERIFY(!CanvasBoardLook::fromMap({}).newLook);
    const CanvasBoardLook look = CanvasBoardLook::fromMap(
            {{u"accent"_s, QColor(u"#ff0000"_s)}, {u"radius"_s, 9}, {u"dark"_s, true}});
    QCOMPARE(look.accent, at::rgb(0xff0000));
    QCOMPARE(look.radius, 9.0f);
    QVERIFY(look.dark);
}

QTEST_MAIN(TestAtramentCanvasBoard)
#include "tst_atrament_canvasboard.moc"
