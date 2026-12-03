// The link graph drawn by Atrament (src/app/views/atrament/graphview.h; docs/ATRAMENT.md "Views of
// the notebook", Graph): a GraphModel over a small notebook (tests/app/planning's makeIndex), its
// layout settled on this thread, drawn headless on Atrament's test platform as GraphItem draws it —
// the camera fitting the graph, discs by kind, edges, labels — with the mouse's and a finger's
// gestures (hover, click, tap then tap, a node dragged, the background panned, the wheel) and the
// commands GraphView.qml gives (zoomBy, fitAll, centerOn, panBy, select).
#include "graphframe.h"
#include "graphmodel.h"
#include "graphview.h"
#include "pageicons.h"
#include "planningtest.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QTest>

#include <cmath>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::planning::GraphModel;
using brulion::planning::test::Files;
using brulion::planning::test::makeIndex;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace graphframe = brulion::planning::graphframe;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

const Files &notebook()
{
    static const Files files = {
            {u"A.md"_s, u"Link do [[B]] i [[C]] #projekt\n"_s},
            {u"B.md"_s, u"Wraca do [[A]], dalej [[D]]\n"_s},
            {u"C.md"_s, u"Tylko [[A]] i [[Nieistniejąca strona]] #projekt\n"_s},
            {u"D.md"_s, u"Na końcu łańcucha, [[E]]\n"_s},
            {u"E.md"_s, u"Ostatnia\n"_s},
            {u"journals/2026-10-15.md"_s, u"- Dziś o [[A]]\n"_s},
            {u"Żółw.md"_s, u"Strona o żółwiu, link do [[A]]\n"_s},
    };
    return files;
}

struct Harness {
    decltype(makeIndex(Files{})) index = makeIndex(notebook());
    GraphModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<LinkGraphView> view;
    QStringList actions;

    explicit Harness(bool touch = false, at::Size size = {800, 600}) : tw(platform->newWindow(size, 1))
    {
        model.setActive(false); // (no worker: the steps on this thread)
        model.setVaultIndex(index.get());
        model.step(300);
        view = app.newEntity<LinkGraphView>(&model);
        view.update(app, [this, touch](LinkGraphView &v, at::Context<LinkGraphView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            GraphLook look;
            look.touch = touch;
            v.setLook(look, cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const LinkGraphView &graph() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    // Where node `id` is drawn now (window px).
    at::Point nodePoint(const QString &id)
    {
        const std::optional<at::Rect> b = graph().nodeBounds(model.indexOf(id));
        return b ? b->center() : at::Point{-1, -1};
    }
    int quads(at::Color c)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == c)
                ++n;
        return n;
    }
    void command(const QString &name, const QVariantMap &args = {})
    {
        view.update(app, [&](LinkGraphView &v, at::Context<LinkGraphView> &cx) { v.command(name, args, cx); });
        tw.settle();
    }
};

} // namespace

class TestAtramentGraph : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void fittedAndDrawn();
    void hoverAndClickOpen();
    void fingerSelectsThenOpens();
    void nodeDraggedAndBackgroundPanned();
    void wheelZoomsAtThePointer();
    void pinchZoomsAtItsCentre();
    void commands();
    void keys();
    void newLookLabelsInsideTheView();
    void newLookDotsTodayAndLit();
    void oldLookUnchanged();
    void lookFromItsMap();
};

// At first the camera fits the whole graph (graphframe::fitCamera): every node inside the view; a
// disc per page in the page colour, the edges, labels; named for screen readers by its pages.
void TestAtramentGraph::fittedAndDrawn()
{
    Harness h;
    QVERIFY(h.model.nodeCount() >= 6);
    const graphframe::Camera fitted =
            graphframe::fitCamera(h.model.bounds(), QSizeF(800, 600), graphframe::Fit{});
    QCOMPARE(h.graph().camera().zoom, fitted.zoom);
    for (int i = 0; i < h.model.nodeCount(); ++i) {
        const std::optional<at::Rect> b = h.graph().nodeBounds(i);
        QVERIFY2(b && b->left() >= 0 && b->right() <= 800 && b->top() >= 0 && b->bottom() <= 600, qPrintable(h.model.nodes().at(i).id));
    }
    int pages = 0;
    for (const GraphModel::Node &n : h.model.nodes())
        pages += n.kind == GraphModel::Kind::Page ? 1 : 0;
    QCOMPARE(h.quads(h.graph().look().page), pages);
    QVERIFY2(h.dump().contains(u"Link graph"_s), qPrintable(h.dump()));
    QVERIFY(h.graph().drawnLabels() > 0);
}

// The mouse over a node highlights it and its neighbours (told: "hovered"); a click opens it.
void TestAtramentGraph::hoverAndClickOpen()
{
    Harness h;
    const at::Point a = h.nodePoint(u"A.md"_s);
    QVERIFY(a.x >= 0);
    h.tw.simulateMouseMove(a);
    h.tw.settle();
    QCOMPARE(h.graph().hoveredId(), u"A.md"_s);
    QVERIFY2(h.actions.last().startsWith(u"hovered id=A.md x="_s), qPrintable(h.actions.join(u'|'))); // (its place: the card's)
    // (The others dimmed: the page colour faded, the highlight's ring.)
    QVERIFY(h.quads(h.graph().look().page.fadedBy(0.28f)) > 0);
    h.tw.simulateClick(a);
    QCOMPARE(h.actions.last(), u"open id=A.md"_s);
    QCOMPARE(h.graph().selectedId(), u"A.md"_s);
    // The background: the selection cleared.
    h.tw.simulateClick({4, 4});
    QCOMPARE(h.actions.last(), u"background"_s);
    QCOMPARE(h.graph().selectedId(), QString());
}

// A finger: the first tap selects (told with the node's place, for the card), a second opens it.
void TestAtramentGraph::fingerSelectsThenOpens()
{
    Harness h(true, {412, 700});
    const at::Point b = h.nodePoint(u"B.md"_s);
    h.tw.simulateTap(b);
    h.tw.settle();
    QCOMPARE(h.graph().selectedId(), u"B.md"_s);
    QVERIFY2(h.actions.last().startsWith(u"selected id=B.md"_s), qPrintable(h.actions.join(u'|')));
    h.tw.simulateTap(h.nodePoint(u"B.md"_s));
    QCOMPARE(h.actions.last(), u"open id=B.md"_s);
}

// A node dragged follows the pointer (the model's drag); the background dragged pans the camera.
void TestAtramentGraph::nodeDraggedAndBackgroundPanned()
{
    Harness h;
    const at::Point e = h.nodePoint(u"E.md"_s);
    h.tw.simulateMouseDown(e);
    h.tw.simulateMouseMove({e.x + 30, e.y + 20}, at::MouseButton::Left);
    h.tw.simulateMouseMove({e.x + 60, e.y + 40}, at::MouseButton::Left);
    h.tw.simulateMouseUp({e.x + 60, e.y + 40});
    h.tw.settle();
    const at::Point moved = h.nodePoint(u"E.md"_s);
    QVERIFY2(std::abs(moved.x - (e.x + 60)) < 2 && std::abs(moved.y - (e.y + 40)) < 2,
             qPrintable(u"%1,%2"_s.arg(moved.x).arg(moved.y)));
    QVERIFY(!h.actions.contains(u"open id=E.md"_s)); // (a drag, not a click)
    const graphframe::Camera before = h.graph().camera();
    h.tw.simulateMouseDown({4, 4});
    h.tw.simulateMouseMove({54, 34}, at::MouseButton::Left);
    h.tw.simulateMouseUp({54, 34});
    h.tw.settle();
    QCOMPARE(h.graph().camera().cx, before.cx - 50 / before.zoom);
    QCOMPARE(h.graph().camera().cy, before.cy - 30 / before.zoom);
    QVERIFY(!h.actions.contains(u"background"_s));
}

// The wheel zooms at the pointer (the world point under it stays); a touchpad's scroll pans.
void TestAtramentGraph::wheelZoomsAtThePointer()
{
    Harness h;
    const at::Point p{300, 200};
    const QPointF world = h.graph().camera().toWorld({p.x, p.y}, QSizeF(800, 600));
    const double zoom = h.graph().camera().zoom;
    h.tw.simulateScroll(p, {0, -48}); // (a notch up)
    h.tw.settle();
    QVERIFY(std::abs(h.graph().camera().zoom - zoom * graphframe::wheelFactor(120)) < 1e-6);
    const QPointF still = h.graph().camera().toScreen(world.x(), world.y(), QSizeF(800, 600));
    QVERIFY(std::abs(still.x() - p.x) < 0.01 && std::abs(still.y() - p.y) < 0.01);
}

// GraphView.qml's commands: zoomBy, panBy, centerOn, fitAll, select.
// Two fingers: each step's scale zooms the camera around the pinch's centre (the world point under
// it stays there); the camera then the user's (no fitting any more).
void TestAtramentGraph::pinchZoomsAtItsCentre()
{
    Harness h(true);
    const graphframe::Camera before = h.graph().camera();
    const QPointF centre(300, 200);
    const QPointF world = before.toWorld(centre, QSizeF(800, 600));
    h.tw.simulatePinch({300, 200}, 1, at::TouchPhase::Started);
    h.tw.simulatePinch({300, 200}, 1.5f, at::TouchPhase::Moved);
    h.tw.simulatePinch({300, 200}, 1.2f, at::TouchPhase::Moved);
    h.tw.simulatePinch({300, 200}, 1, at::TouchPhase::Ended);
    h.tw.settle();
    const graphframe::Camera after = h.graph().camera();
    QVERIFY(std::abs(after.zoom - before.zoom * 1.8) < 1e-3);
    const QPointF still = after.toScreen(world.x(), world.y(), QSizeF(800, 600));
    QVERIFY(std::abs(still.x() - 300) < 0.5 && std::abs(still.y() - 200) < 0.5);
    QVERIFY(h.actions.contains(u"moved"_s));
}

// The new look: no label runs out of the view (the graph panned so nodes sit at its edge); the old
// look lets them run out as GraphItem does.
void TestAtramentGraph::newLookLabelsInsideTheView()
{
    for (const bool newLook : {false, true}) {
        Harness h;
        h.view.update(h.app, [newLook](LinkGraphView &v, at::Context<LinkGraphView> &cx) {
            GraphLook look = v.look();
            look.newLook = newLook;
            look.labelZoom = 0.01f; // (every label shown)
            v.setLook(look, cx);
        });
        // The camera so far right that the nodes stand at the view's right edge.
        const at::Rect first = *h.graph().nodeBounds(0);
        h.command(u"panBy"_s, {{u"dx"_s, 800 - first.center().x}, {u"dy"_s, 0}});
        bool outside = false;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == h.graph().look().labelBackground)
                outside = outside || q->bounds.right() > 800.5f;
        QCOMPARE(outside, !newLook);
    }
}

// The new look's fields (Theme.newLook; docs/REDESIGN.md "Screens → Graph"), distinct colours.
static GraphLook newLookOf(GraphLook look, bool on)
{
    look.newLook = on;
    look.today = at::rgb(0xff7a66);
    look.lit = at::rgb(0xededf0);
    look.todayDate = QDate(2026, 10, 15);
    return look;
}

// The new look: each dot ringed in Ground (a disc of the background a little wider under it), today's
// daily note in the today colour; a node highlighted lights it and its neighbours (the lit colour),
// the others dimmed.
void TestAtramentGraph::newLookDotsTodayAndLit()
{
    Harness h;
    h.view.update(h.app,
                  [](LinkGraphView &v, at::Context<LinkGraphView> &cx) { v.setLook(newLookOf(v.look(), true), cx); });
    h.tw.settle();
    const GraphLook &look = h.graph().look();
    QCOMPARE(h.quads(look.today), 1); // (the journal of 2026-10-15)
    QCOMPARE(h.quads(look.journal), 0);
    // A ring of Ground under every disc but a missing page's (a ring itself, Ground inside), and
    // the view's own Ground.
    QCOMPARE(h.quads(look.background), h.model.nodeCount() + 1);
    const at::Rect a = *h.graph().nodeBounds(h.model.indexOf(u"A.md"_s));
    bool ringed = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == look.background)
            ringed = ringed
                     || (std::abs(q->bounds.width() - a.width() - 3) <= 1
                         && std::abs(q->bounds.height() - a.height() - 3) <= 1
                         && std::abs(q->bounds.center().x - a.center().x) <= 0.5f
                         && std::abs(q->bounds.center().y - a.center().y) <= 0.5f);
    QVERIFY(ringed); // (1.5 px of Ground on each side, centred)
    QCOMPARE(h.quads(look.lit), 0);
    // A hovered: A and its neighbours lit (pages; today stays coral), the others dimmed.
    h.tw.simulateMouseMove(a.center());
    h.tw.settle();
    const QStringList hood = h.model.neighbors(u"A.md"_s) << u"A.md"_s;
    int litPages = 0;
    for (const QString &id : hood)
        litPages += h.model.nodes().at(h.model.indexOf(id)).kind == GraphModel::Kind::Page ? 1 : 0;
    QCOMPARE(h.quads(look.lit), litPages);
    QCOMPARE(h.quads(look.today), 1);
    QVERIFY(h.quads(look.page.fadedBy(0.28f)) > 0);
    // No day known: nothing is today (not the pages without a day either).
    Harness unknown;
    unknown.view.update(unknown.app, [](LinkGraphView &v, at::Context<LinkGraphView> &cx) {
        GraphLook l = newLookOf(v.look(), true);
        l.todayDate = QDate();
        v.setLook(l, cx);
    });
    unknown.tw.settle();
    QCOMPARE(unknown.quads(look.today), 0);
}

// With the new look off its fields change nothing: the same frame as a look without them.
void TestAtramentGraph::oldLookUnchanged()
{
    Harness before;
    Harness after;
    after.view.update(after.app, [](LinkGraphView &v, at::Context<LinkGraphView> &cx) {
        v.setLook(newLookOf(v.look(), false), cx);
    });
    after.tw.settle();
    QVERIFY(before.tw.lastScene()->primitives() == after.tw.lastScene()->primitives());
    for (Harness *h : {&before, &after}) {
        h->tw.simulateMouseMove(h->nodePoint(u"A.md"_s));
        h->tw.settle();
    }
    QVERIFY(before.tw.lastScene()->primitives() == after.tw.lastScene()->primitives());
}

void TestAtramentGraph::commands()
{
    Harness h;
    const graphframe::Camera fitted = h.graph().camera();
    h.command(u"zoomBy"_s, {{u"factor"_s, 2.0}});
    QCOMPARE(h.graph().camera().zoom, fitted.zoom * 2);
    h.command(u"panBy"_s, {{u"dx"_s, 20}, {u"dy"_s, -10}});
    QCOMPARE(h.graph().camera().cx, fitted.cx - 20 / (fitted.zoom * 2));
    h.command(u"centerOn"_s, {{u"id"_s, u"D.md"_s}, {u"zoom"_s, 3.0}});
    const QPointF d = h.model.position(h.model.indexOf(u"D.md"_s));
    QCOMPARE(h.graph().camera().cx, d.x());
    QCOMPARE(h.graph().camera().zoom, 3.0);
    h.command(u"fitAll"_s);
    QCOMPARE(h.graph().camera().zoom, fitted.zoom);
    h.command(u"select"_s, {{u"id"_s, u"C.md"_s}});
    QCOMPARE(h.graph().selectedId(), u"C.md"_s);
    h.command(u"select"_s, {{u"id"_s, QString()}});
    QCOMPARE(h.graph().selectedId(), QString());
}

// GraphView's keys: + / − zoom, 0 fits, the arrows pan, Enter opens the selected node, Escape
// clears it (told); other keys and modifiers are not the graph's.
void TestAtramentGraph::keys()
{
    Harness h;
    const graphframe::Camera fitted = h.graph().camera();
    QVERIFY(h.tw.simulateKeystrokes(u"+"));
    QCOMPARE(h.graph().camera().zoom, fitted.zoom * 1.25);
    QVERIFY(h.tw.simulateKeystrokes(u"-"));
    QCOMPARE(h.graph().camera().zoom, fitted.zoom * 1.25 * 0.8);
    QVERIFY(h.tw.simulateKeystrokes(u"0"));
    QCOMPARE(h.graph().camera().zoom, fitted.zoom);
    const double z = h.graph().camera().zoom;
    QVERIFY(h.tw.simulateKeystrokes(u"left"));
    QCOMPARE(h.graph().camera().cx, fitted.cx - 60 / z);
    QVERIFY(h.tw.simulateKeystrokes(u"right up"));
    QCOMPARE(h.graph().camera().cx, fitted.cx);
    QCOMPARE(h.graph().camera().cy, fitted.cy - 60 / z);
    QVERIFY(h.tw.simulateKeystrokes(u"down"));
    QCOMPARE(h.graph().camera().cy, fitted.cy);
    QVERIFY(!h.tw.simulateKeystrokes(u"enter")); // (nothing selected)
    h.command(u"select"_s, {{u"id"_s, u"B.md"_s}});
    QVERIFY(h.tw.simulateKeystrokes(u"enter"));
    QCOMPARE(h.actions.last(), u"open id=B.md"_s);
    QVERIFY(h.tw.simulateKeystrokes(u"escape"));
    QCOMPARE(h.actions.last(), u"selected id="_s);
    QCOMPARE(h.graph().selectedId(), QString());
    QVERIFY(!h.tw.simulateKeystrokes(u"escape"));
    QVERIFY(!h.tw.simulateKeystrokes(u"x"));
    QVERIFY(!h.tw.simulateKeystrokes(u"ctrl-0"));
}

void TestAtramentGraph::lookFromItsMap()
{
    const GraphLook look = GraphLook::fromMap({{u"page"_s, QColor(u"#102030"_s)},
                                               {u"labelZoom"_s, 1.0},
                                               {u"fitTop"_s, 64},
                                               {u"touch"_s, true},
                                               {u"today"_s, QColor(u"#ff7a66"_s)},
                                               {u"lit"_s, QColor(u"#ededf0"_s)},
                                               {u"todayDate"_s, u"2026-10-14"_s},
                                               {u"uiFamily"_s, u"Brulion Inter"_s}});
    QCOMPARE(look.page, at::rgb(0x102030));
    QCOMPARE(look.labelZoom, 1.0f);
    QCOMPARE(look.fitTop, 64.0f);
    QVERIFY(look.touch);
    QCOMPARE(look.today, at::rgb(0xff7a66));
    QCOMPARE(look.lit, at::rgb(0xededf0));
    QCOMPARE(look.todayDate, QDate(2026, 10, 14));
    QVERIFY(!GraphLook::fromMap({}).touch);
    QVERIFY(GraphLook::fromMap({}).todayDate.isNull());
}

QTEST_MAIN(TestAtramentGraph)
#include "tst_atrament_graph.moc"
