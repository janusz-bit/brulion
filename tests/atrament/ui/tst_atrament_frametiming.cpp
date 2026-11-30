// Atrament's frame profiler (src/atrament/ui/frametiming.h), after GPUI's: each frame a window
// draws, with its phases' times and its present, collected while tracing is on — what a benchmark
// or a debug overlay reads without a hook of its own.

#include "ui/atrament.h"
#include "ui/frametiming.h"
#include "ui/testplatform.h"

#include <QtTest>

#include <memory>

using namespace brulion::atrament;

namespace {

struct Boxes {
    int count = 3;
    AnyElement render(Window &, Context<Boxes> &)
    {
        Div d = div().flexCol().gap(4).p(8);
        for (int i = 0; i < count; ++i)
            std::move(d).child(div().h(20).bg(rgb(0x3366cc)));
        return std::move(d);
    }
};

} // namespace

class TestAtramentFrameTiming : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void cleanup() { setFrameTimingEnabled(false); }
    void nothingWhileTracingIsOff();
    void eachFrameWithItsPhases();
    void aCollectorSeesOnlyWhatCameAfterIt();
    void theRingKeepsTheLatest();
};

void TestAtramentFrameTiming::nothingWhileTracingIsOff()
{
    FrameTimingCollector collector;
    auto platform = std::make_shared<TestPlatform>();
    App app(platform);
    TestWindow &tw = platform->newWindow({200, 120}, 1);
    app.openWindow(tw, app.newEntity<Boxes>());
    tw.settle();
    QVERIFY(collector.collectUnseen().empty());
}

void TestAtramentFrameTiming::eachFrameWithItsPhases()
{
    setFrameTimingEnabled(true);
    FrameTimingCollector collector;
    auto platform = std::make_shared<TestPlatform>();
    App app(platform);
    TestWindow &tw = platform->newWindow({200, 120}, 1);
    tw.setRasterize(true);
    Entity<Boxes> boxes = app.newEntity<Boxes>();
    Window &window = app.openWindow(tw, boxes);
    tw.settle();
    boxes.update(app, [](Boxes &b, Context<Boxes> &cx) {
        b.count = 5;
        cx.notify();
    });
    tw.settle();
    const std::vector<FrameTiming> frames = collector.collectUnseen();
    QCOMPARE(frames.size(), std::size_t(window.frameCount()));
    QCOMPARE(frames.size(), std::size_t(2));
    for (const FrameTiming &f : frames) {
        QCOMPARE(f.window, &window);
        // In order: the frame started, laid out, prepainted, painted, presented.
        QVERIFY(f.start <= f.laidOut);
        QVERIFY(f.laidOut <= f.prepainted);
        QVERIFY(f.prepainted <= f.painted);
        QVERIFY(f.painted <= f.presentStart);
        QVERIFY(f.presentStart <= f.presentEnd);
        QVERIFY(f.primitives > 0);
    }
    QCOMPARE(frames[0].frame + 1, frames[1].frame);
    QVERIFY(frames[1].primitives > frames[0].primitives); // (five boxes, not three)
    // The CPU renderer's raster is the present's time.
    QVERIFY(frames[1].presentEnd > frames[1].presentStart);
}

void TestAtramentFrameTiming::aCollectorSeesOnlyWhatCameAfterIt()
{
    setFrameTimingEnabled(true);
    auto platform = std::make_shared<TestPlatform>();
    App app(platform);
    TestWindow &tw = platform->newWindow({200, 120}, 1);
    Entity<Boxes> boxes = app.newEntity<Boxes>();
    app.openWindow(tw, boxes);
    tw.settle();
    FrameTimingCollector late;
    QVERIFY(late.collectUnseen().empty());
    boxes.update(app, [](Boxes &, Context<Boxes> &cx) { cx.notify(); });
    tw.settle();
    QCOMPARE(late.collectUnseen().size(), std::size_t(1));
    QVERIFY(late.collectUnseen().empty()); // (seen once)
}

void TestAtramentFrameTiming::theRingKeepsTheLatest()
{
    setFrameTimingEnabled(true);
    FrameTimingCollector collector;
    auto platform = std::make_shared<TestPlatform>();
    App app(platform);
    TestWindow &tw = platform->newWindow({100, 60}, 1);
    Entity<Boxes> boxes = app.newEntity<Boxes>();
    Window &window = app.openWindow(tw, boxes);
    tw.settle();
    for (std::size_t k = 0; k < kFrameTimingCapacity + 10; ++k) {
        boxes.update(app, [](Boxes &, Context<Boxes> &cx) { cx.notify(); });
        tw.settle();
    }
    const std::vector<FrameTiming> frames = collector.collectUnseen();
    QCOMPARE(frames.size(), kFrameTimingCapacity);
    QCOMPARE(frames.back().frame, window.frameCount());
}

QTEST_GUILESS_MAIN(TestAtramentFrameTiming)
#include "tst_atrament_frametiming.moc"
