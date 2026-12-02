// GpuFrameBuilder's batches (src/atrament/gpu/gpuframe.h): one instanced draw per batch, so the
// fewer the better — a primitive joins an earlier batch of its kind and texture when nothing drawn
// after that batch overlaps its pixels (painter's order holds wherever pixels overlap). No GPU
// needed: what the batches are is the builder's; that every renderer draws them as the CPU
// renderer does is tst_atrament_gpu's and tst_atrament_qt's.

#include "gpu/gpuframe.h"
#include "gpucases.h"

#include <QtTest>

using namespace brulion::atrament;
using namespace gpucases;

namespace {

MonochromeSprite glyphAt(const AtlasTile &tile, float x, float y)
{
    MonochromeSprite s;
    s.tile = tile;
    s.bounds = Rect::fromXYWH(x, y, float(tile.width), float(tile.height));
    s.mask = everywhere();
    s.color = black();
    return s;
}

std::vector<GpuKind> kinds(const GpuFrame &frame)
{
    std::vector<GpuKind> out;
    for (const GpuBatch &b : frame.batches)
        out.push_back(b.kind);
    return out;
}

} // namespace

class TestAtramentGpuFrame : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void rowsOfTextMakeTwoBatches();
    void aPathsFillRuleIsItsOwnTile();
    void overlappingPrimitivesKeepTheirOrder();
    void aPrimitiveJoinsPastWhatItDoesNotTouch();
    void differentTexturesStayApart();
    void instancesFollowTheirBatches();
};

// A page's rows: each a highlight under its glyphs, the rows apart — every highlight in one
// batch, every glyph in another (not two per row).
void TestAtramentGpuFrame::rowsOfTextMakeTwoBatches()
{
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(6, 8, 0.4f)); });
    QVERIFY(glyph);
    Scene scene;
    for (int row = 0; row < 10; ++row) {
        const float y = float(row) * 20;
        scene.insert(quad(Rect::fromXYWH(4, y, 40, 12), rgb(0xfae2b5)));
        for (int g = 0; g < 4; ++g)
            scene.insert(glyphAt(*glyph, 6 + float(g) * 8, y + 2));
    }
    const GpuFrame frame = GpuFrameBuilder().build(scene, atlas, 100, 200);
    QCOMPARE(kinds(frame), (std::vector<GpuKind>{GpuKind::Quad, GpuKind::Sprite}));
    QCOMPARE(frame.batches[0].count, 10u);
    QCOMPARE(frame.batches[1].count, 40u);
    QCOMPARE(frame.primitives, std::size_t(50));
}

// A quad, a glyph over it, a quad over the glyph: three batches, in that order.
void TestAtramentGpuFrame::overlappingPrimitivesKeepTheirOrder()
{
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(6, 8, 0.4f)); });
    QVERIFY(glyph);
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 20, 20), rgb(0xff0000)));
    scene.insert(glyphAt(*glyph, 4, 4));
    scene.insert(quad(Rect::fromXYWH(5, 5, 4, 4), rgb(0x0000ff)));
    const GpuFrame frame = GpuFrameBuilder().build(scene, atlas, 40, 40);
    QCOMPARE(kinds(frame), (std::vector<GpuKind>{GpuKind::Quad, GpuKind::Sprite, GpuKind::Quad}));
}

// A quad that touches nothing drawn since joins the first batch; one touching the glyph cannot.
void TestAtramentGpuFrame::aPrimitiveJoinsPastWhatItDoesNotTouch()
{
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(6, 8, 0.4f)); });
    QVERIFY(glyph);
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 20, 20), rgb(0xff0000)));
    scene.insert(glyphAt(*glyph, 4, 4));
    scene.insert(quad(Rect::fromXYWH(30, 0, 10, 10), rgb(0x00ff00))); // apart from the glyph
    scene.insert(quad(Rect::fromXYWH(6, 6, 2, 2), rgb(0x0000ff)));    // on the glyph
    const GpuFrame frame = GpuFrameBuilder().build(scene, atlas, 60, 40);
    QCOMPARE(kinds(frame), (std::vector<GpuKind>{GpuKind::Quad, GpuKind::Sprite, GpuKind::Quad}));
    QCOMPARE(frame.batches[0].count, 2u);
    QCOMPARE(frame.batches[2].count, 1u);
}

// The same path filled non-zero and even-odd: two coverages, so two tiles of the path atlas; each
// drawn again finds its own.
void TestAtramentGpuFrame::aPathsFillRuleIsItsOwnTile()
{
    PathBuilder b;
    for (const float inset : {0.0f, 8.0f}) {
        b.moveTo({4 + inset, 4 + inset});
        b.lineTo({36 - inset, 4 + inset});
        b.lineTo({36 - inset, 36 - inset});
        b.lineTo({4 + inset, 36 - inset});
        b.close();
    }
    const PathPrimitive nonZero = std::move(b).build(black(), everywhere());
    PathPrimitive evenOdd = nonZero;
    evenOdd.fillRule = FillRule::EvenOdd;
    Atlas atlas(64);
    GpuFrameBuilder builder;
    const auto draw = [&](const PathPrimitive &p) {
        Scene scene;
        scene.insert(p);
        builder.build(scene, atlas, 40, 40);
    };
    draw(nonZero);
    QCOMPARE(builder.pathAtlas().tileCount(), std::size_t(1));
    draw(evenOdd);
    QCOMPARE(builder.pathAtlas().tileCount(), std::size_t(2));
    draw(nonZero);
    draw(evenOdd);
    QCOMPARE(builder.pathAtlas().tileCount(), std::size_t(2));
}

// Glyphs of two atlas pages: a batch per page, however far apart.
void TestAtramentGpuFrame::differentTexturesStayApart()
{
    Atlas atlas(64); // (the smallest page) a glyph per page
    const auto a = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(40, 40, 0.4f)); });
    const auto b = atlas.getOrInsert(2, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(40, 40, 0.4f)); });
    QVERIFY(a && b && a->page != b->page);
    Scene scene;
    scene.insert(glyphAt(*a, 0, 0));
    scene.insert(glyphAt(*b, 50, 0));
    scene.insert(glyphAt(*a, 100, 0));
    const GpuFrame frame = GpuFrameBuilder().build(scene, atlas, 150, 50);
    QCOMPARE(kinds(frame), (std::vector<GpuKind>{GpuKind::Sprite, GpuKind::Sprite}));
    QCOMPARE(frame.batches[0].count, 2u);
    QCOMPARE(frame.batches[0].texture.page, a->page);
}

// Each batch's instances are contiguous at its offset, in the order they were added.
void TestAtramentGpuFrame::instancesFollowTheirBatches()
{
    Atlas atlas(64);
    const auto glyph = atlas.getOrInsert(1, AtlasKind::Alpha, [] { return std::optional(glyphBitmap(6, 8, 0.4f)); });
    QVERIFY(glyph);
    Scene scene;
    scene.insert(quad(Rect::fromXYWH(0, 0, 10, 10), rgb(0xff0000)));
    scene.insert(glyphAt(*glyph, 0, 20));
    scene.insert(quad(Rect::fromXYWH(20, 0, 10, 10), rgb(0x00ff00)));
    const GpuFrame frame = GpuFrameBuilder().build(scene, atlas, 40, 40);
    QCOMPARE(frame.batches.size(), std::size_t(2));
    std::size_t expected = 0;
    for (const GpuBatch &b : frame.batches) {
        QCOMPARE(b.offset, expected);
        expected += std::size_t(b.count) * gpuKindLayout(b.kind).stride;
    }
    QCOMPARE(frame.instances.size(), expected);
    GpuQuadInstance second{};
    std::memcpy(&second, frame.instances.data() + sizeof(GpuQuadInstance), sizeof second);
    QCOMPARE(second.rect[0], 20.0f); // the second quad after the first in their batch
}

QTEST_GUILESS_MAIN(TestAtramentGpuFrame)
#include "tst_atrament_gpuframe.moc"
