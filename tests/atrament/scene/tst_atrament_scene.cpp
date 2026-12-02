// Atrament's scene: the atlas (packing, keys, eviction) and paths.
#include "scene/atlas.h"
#include "scene/scene.h"

#include <QtTest>

#include <set>

using namespace brulion::atrament;

namespace {

AtlasBitmap alphaBitmap(int w, int h, std::uint8_t value)
{
    AtlasBitmap b;
    b.width = w;
    b.height = h;
    b.bytesPerPixel = 1;
    b.pixels.assign(std::size_t(w * h), value);
    return b;
}

bool overlap(const AtlasTile &a, const AtlasTile &b)
{
    if (a.page != b.page)
        return false;
    return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
}

} // namespace

class TestAtramentScene : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void atlasInsertsOnce();
    void atlasTilesNeverOverlap();
    void atlasBlitsPixels();
    void atlasEmptyBitmap();
    void atlasNewPageWhenFull();
    void atlasHugeTileOwnPage();
    void atlasGarbageCollection();
    void atlasRejectsWrongFormat();
    void pathBounds();
    void sceneBoundsUnderMask();
    void damageOfTheSameSceneIsNone();
    void damageOfAChangedPrimitive();
    void damageWhateverTheOrder();
    void damageOfNewAndGonePrimitivesCutByTheirMasks();
    void damageOfEveryKind();
    void damageOfAChangeAmidManyKeptInOrder();
};

void TestAtramentScene::atlasInsertsOnce()
{
    Atlas atlas(256);
    int made = 0;
    auto make = [&]() -> std::optional<AtlasBitmap> {
        ++made;
        return alphaBitmap(10, 12, 200);
    };
    const auto a = atlas.getOrInsert(42, AtlasKind::Alpha, make);
    const auto b = atlas.getOrInsert(42, AtlasKind::Alpha, make);
    QVERIFY(a && b);
    QCOMPARE(made, 1);
    QCOMPARE(a->x, b->x);
    QCOMPARE(a->width, 10);
    QCOMPARE(a->height, 12);
    QCOMPARE(atlas.tileCount(), std::size_t(1));
    QVERIFY(atlas.find(42));
    QVERIFY(!atlas.find(43));
}

void TestAtramentScene::atlasTilesNeverOverlap()
{
    Atlas atlas(256);
    std::vector<AtlasTile> tiles;
    for (int i = 0; i < 300; ++i) {
        const int w = 3 + (i * 7) % 29;
        const int h = 4 + (i * 13) % 23;
        const auto t = atlas.getOrInsert(std::uint64_t(i), AtlasKind::Alpha,
                [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(w, h, 1); });
        QVERIFY(t);
        QVERIFY(t->x >= 1 && t->y >= 1);
        QVERIFY(t->x + t->width <= atlas.pages()[t->page].width);
        QVERIFY(t->y + t->height <= atlas.pages()[t->page].height);
        for (const AtlasTile &o : tiles)
            QVERIFY(!overlap(*t, o));
        tiles.push_back(*t);
    }
}

void TestAtramentScene::atlasBlitsPixels()
{
    Atlas atlas(128);
    AtlasBitmap b = alphaBitmap(3, 2, 0);
    for (int i = 0; i < 6; ++i)
        b.pixels[std::size_t(i)] = std::uint8_t(10 * (i + 1));
    const auto t = atlas.getOrInsert(1, AtlasKind::Alpha, [&]() -> std::optional<AtlasBitmap> { return b; });
    QVERIFY(t);
    const AtlasPage &page = atlas.pages()[t->page];
    QCOMPARE(int(page.alpha(t->x, t->y)), 10);
    QCOMPARE(int(page.alpha(t->x + 2, t->y)), 30);
    QCOMPARE(int(page.alpha(t->x, t->y + 1)), 40);
    QCOMPARE(int(page.alpha(t->x + 2, t->y + 1)), 60);
    // The padding around a tile stays empty.
    QCOMPARE(int(page.alpha(t->x + 3, t->y)), 0);
    QVERIFY(!page.dirty.isEmpty());
    QVERIFY(page.revision > 0);
    QCOMPARE(page.cleanRevision, std::uint64_t(0));
    atlas.markClean(t->page);
    QVERIFY(atlas.pages()[t->page].dirty.isEmpty());
    // What a GPU mirror compares its copy with: dirty holds the changes after this revision.
    QCOMPARE(atlas.pages()[t->page].cleanRevision, atlas.pages()[t->page].revision);

    AtlasBitmap c;
    c.width = 1;
    c.height = 1;
    c.bytesPerPixel = 4;
    c.pixels = { 1, 2, 3, 4 };
    const auto ct = atlas.getOrInsert(2, AtlasKind::Color, [&]() -> std::optional<AtlasBitmap> { return c; });
    QVERIFY(ct);
    QVERIFY(ct->page != t->page);
    QCOMPARE(atlas.pages()[ct->page].color(ct->x, ct->y), (Pixel { 1, 2, 3, 4 }));
}

void TestAtramentScene::atlasEmptyBitmap()
{
    Atlas atlas(64);
    int made = 0;
    const auto t = atlas.getOrInsert(7, AtlasKind::Alpha, [&]() -> std::optional<AtlasBitmap> {
        ++made;
        return AtlasBitmap {};
    });
    QVERIFY(t);
    QVERIFY(t->isEmpty());
    atlas.getOrInsert(7, AtlasKind::Alpha, [&]() -> std::optional<AtlasBitmap> {
        ++made;
        return AtlasBitmap {};
    });
    QCOMPARE(made, 1);
    QVERIFY(atlas.pages().empty());
}

void TestAtramentScene::atlasNewPageWhenFull()
{
    Atlas atlas(64);
    std::set<std::uint32_t> pages;
    for (int i = 0; i < 40; ++i) {
        const auto t = atlas.getOrInsert(std::uint64_t(i), AtlasKind::Alpha,
                [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(20, 20, 9); });
        QVERIFY(t);
        pages.insert(t->page);
    }
    // 4 tiles of 22×22 fit a 64×64 page.
    QCOMPARE(pages.size(), std::size_t(10));
}

void TestAtramentScene::atlasHugeTileOwnPage()
{
    Atlas atlas(64);
    const auto t = atlas.getOrInsert(1, AtlasKind::Alpha,
            [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(100, 30, 5); });
    QVERIFY(t);
    QCOMPARE(atlas.pages()[t->page].width, 102);
    QCOMPARE(int(atlas.pages()[t->page].alpha(t->x + 99, t->y + 29)), 5);
}

void TestAtramentScene::atlasGarbageCollection()
{
    Atlas atlas(64);
    atlas.beginFrame();
    atlas.getOrInsert(1, AtlasKind::Alpha, [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(20, 20, 1); });
    atlas.getOrInsert(2, AtlasKind::Alpha, [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(20, 20, 1); });
    for (int f = 0; f < 5; ++f) {
        atlas.beginFrame();
        QVERIFY(atlas.find(1)); // 1 stays in use, 2 does not
        atlas.collectGarbage(3);
    }
    QVERIFY(atlas.find(1));
    QVERIFY(!atlas.find(2));
    // Once nothing uses the page, it is cleared and packed from the top again.
    for (int f = 0; f < 5; ++f) {
        atlas.beginFrame();
        atlas.collectGarbage(3);
    }
    QCOMPARE(atlas.tileCount(), std::size_t(0));
    const auto t = atlas.getOrInsert(3, AtlasKind::Alpha,
            [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(20, 20, 1); });
    QVERIFY(t);
    QCOMPARE(t->y, 1);
    QCOMPARE(t->x, 1);
}

void TestAtramentScene::atlasRejectsWrongFormat()
{
    Atlas atlas(64);
    const auto t = atlas.getOrInsert(1, AtlasKind::Color,
            [&]() -> std::optional<AtlasBitmap> { return alphaBitmap(4, 4, 1); }); // 1 byte per pixel
    QVERIFY(!t);
    QVERIFY(!atlas.find(1));
}

void TestAtramentScene::pathBounds()
{
    PathBuilder b;
    b.moveTo({ 10, 10 });
    b.lineTo({ 30, 10 });
    b.quadTo({ 40, 20 }, { 30, 30 });
    b.close();
    b.arcTo({ 0, 0 }, 5, 0, float(M_PI));
    const PathPrimitive p = std::move(b).build(black(), ContentMask { Rect::fromXYWH(0, 0, 100, 100) });
    QCOMPARE(p.contourEnds.size(), std::size_t(2));
    QVERIFY(p.bounds.left() <= -5 + 0.01f);
    QVERIFY(p.bounds.right() > 34 && p.bounds.right() <= 35.01f);
    QCOMPARE(p.bounds.bottom(), 30.0f);
}

void TestAtramentScene::sceneBoundsUnderMask()
{
    Scene scene;
    Quad q;
    q.bounds = Rect::fromXYWH(0, 0, 100, 100);
    q.mask = ContentMask { Rect::fromXYWH(10, 10, 20, 20) };
    q.background = Background::solid(white());
    scene.insert(q);
    Shadow s;
    s.bounds = Rect::fromXYWH(200, 200, 10, 10);
    s.mask = ContentMask { Rect::fromXYWH(0, 0, 1000, 1000) };
    s.blurRadius = 4;
    scene.insert(s);
    const Rect b = scene.bounds();
    QCOMPARE(b.left(), 10.0f);
    QVERIFY(b.right() > 210 + 6);
}

// --- Damage: the pixels two frames' scenes differ in (Window's Scene::damage) -------------------

namespace {
Quad quad(Rect bounds, Color colour, Rect mask = Rect{{0, 0}, {1000, 1000}})
{
    Quad q;
    q.bounds = bounds;
    q.mask = ContentMask{mask};
    q.background = Background::solid(colour);
    return q;
}
Scene sceneOf(std::initializer_list<Primitive> primitives)
{
    Scene s;
    for (const Primitive &p : primitives)
        s.insert(p);
    return s;
}
} // namespace

void TestAtramentScene::damageOfTheSameSceneIsNone()
{
    const Scene a = sceneOf({quad({{0, 0}, {10, 10}}, rgb(0xff0000)), quad({{20, 0}, {10, 10}}, rgb(0x00ff00))});
    const Scene b = sceneOf({quad({{0, 0}, {10, 10}}, rgb(0xff0000)), quad({{20, 0}, {10, 10}}, rgb(0x00ff00))});
    QVERIFY(sceneDamage(a, b).isEmpty());
    QVERIFY(sceneDamage(Scene{}, Scene{}).isEmpty());
    // A scene cleared for the next frame has no damage until the Window gives it its own.
    Scene c = a;
    c.setDamage(Rect{{0, 0}, {5, 5}});
    c.clear();
    QVERIFY(!c.damage() && c.isEmpty());
}

// A primitive changed (its colour): its bounds, nothing else.
void TestAtramentScene::damageOfAChangedPrimitive()
{
    const Scene a = sceneOf({quad({{0, 0}, {10, 10}}, rgb(0xff0000)), quad({{20, 5}, {10, 10}}, rgb(0x00ff00))});
    const Scene b = sceneOf({quad({{0, 0}, {10, 10}}, rgb(0xff0000)), quad({{20, 5}, {10, 10}}, rgb(0x0000ff))});
    QCOMPARE(sceneDamage(a, b), (Rect{{20, 5}, {10, 10}}));
    // Moved: where it was and where it is.
    const Scene c = sceneOf({quad({{0, 0}, {10, 10}}, rgb(0xff0000)), quad({{40, 5}, {10, 10}}, rgb(0x00ff00))});
    QCOMPARE(sceneDamage(a, c), (Rect{{20, 5}, {30, 10}}));
}

// The same primitives in another order: nothing (the batches' order is the renderer's).
void TestAtramentScene::damageWhateverTheOrder()
{
    const Quad red = quad({{0, 0}, {10, 10}}, rgb(0xff0000));
    const Quad green = quad({{20, 0}, {10, 10}}, rgb(0x00ff00));
    QVERIFY(sceneDamage(sceneOf({red, green, red}), sceneOf({red, red, green})).isEmpty());
    // A second copy is one more, not the same one.
    QCOMPARE(sceneDamage(sceneOf({red}), sceneOf({red, red})), red.bounds);
}

// A new primitive and a gone one: their visible parts (cut by their masks), the union.
void TestAtramentScene::damageOfNewAndGonePrimitivesCutByTheirMasks()
{
    const Quad kept = quad({{0, 0}, {10, 10}}, rgb(0xff0000));
    const Quad gone = quad({{100, 100}, {50, 50}}, rgb(0x00ff00), {{100, 100}, {20, 20}});
    const Quad added = quad({{200, 0}, {10, 10}}, rgb(0x0000ff));
    QCOMPARE(sceneDamage(sceneOf({kept, gone}), sceneOf({kept, added})), (Rect{{100, 0}, {110, 120}}));
    QCOMPARE(sceneDamage(sceneOf({kept}), sceneOf({kept, added})), added.bounds);
    QCOMPARE(sceneDamage(sceneOf({kept, gone}), sceneOf({kept})), (Rect{{100, 100}, {20, 20}}));
    QCOMPARE(sceneDamage(sceneOf({gone, kept}), sceneOf({kept})), (Rect{{100, 100}, {20, 20}})); // (the first gone)
}

// A frame like the one before but for a row in the middle (a keystroke): many primitives kept in
// order before and after it; only the changed, added and gone ones count, and the ones between
// that only swapped places do not.
void TestAtramentScene::damageOfAChangeAmidManyKeptInOrder()
{
    std::vector<Quad> rows;
    for (int i = 0; i < 200; ++i)
        rows.push_back(quad({{0, float(i) * 4}, {100, 3}}, rgb(0x101010 * (i % 8)))); // (inside the mask)
    const auto sceneFrom = [](const std::vector<Quad> &quads) {
        Scene s;
        for (const Quad &q : quads)
            s.insert(q);
        return s;
    };
    const Scene before = sceneFrom(rows);
    std::vector<Quad> typed = rows;
    typed[100].background = Background::solid(rgb(0xff0000));          // changed
    typed.insert(typed.begin() + 101, quad({{0, 401}, {50, 3}}, rgb(0)));   // added
    std::swap(typed[98], typed[99]);                                    // the same, swapped
    typed.erase(typed.begin() + 150);                                   // gone (row 149)
    QCOMPARE(sceneDamage(before, sceneFrom(typed)), (Rect{{0, 400}, {100, 199}}));
    QCOMPARE(sceneDamage(sceneFrom(typed), before), (Rect{{0, 400}, {100, 199}}));
    // Fewer at the end, more at the start: the scenes' ends never overlap.
    std::vector<Quad> shorter(rows.begin(), rows.begin() + 10);
    QCOMPARE(sceneDamage(before, sceneFrom(shorter)), (Rect{{0, 40}, {100, 759}}));
    std::vector<Quad> doubled = {rows[0]};
    doubled.insert(doubled.end(), rows.begin(), rows.end());
    QCOMPARE(sceneDamage(before, sceneFrom(doubled)), rows[0].bounds);
    // −0 and +0 are equal (operator==), so they hash alike: amid other primitives, out of order.
    const Quad positive = quad({{0, 0}, {10, 10}}, rgb(0xff0000));
    Quad negative = positive;
    negative.bounds.origin = {-0.0f, -0.0f};
    const Quad other = quad({{20, 0}, {10, 10}}, rgb(0x00ff00));
    QVERIFY(sceneDamage(sceneOf({other, positive, other}), sceneOf({other, other, negative})).isEmpty());
}

// Every kind compared by all its values: one value changed is a change.
void TestAtramentScene::damageOfEveryKind()
{
    const ContentMask all{{{0, 0}, {1000, 1000}}};
    Shadow shadow{{{10, 10}, {20, 20}}, all, {}, rgb(0), 4};
    MonochromeSprite glyph{{{40, 0}, {8, 12}}, all, rgb(0x101010), AtlasTile{0, AtlasKind::Alpha, 1, 2, 8, 12}};
    ColorSprite emoji{{{60, 0}, {16, 16}}, all, AtlasTile{0, AtlasKind::Color, 3, 4, 16, 16}};
    Picture picture{{{80, 0}, {16, 16}}, all, {}, ImageData::make(1, 1, {Pixel{1, 2, 3, 255}}), {}};
    PathPrimitive path{all, rgb(0x202020), {{100, 0}, {10, 10}}, {{100, 0}, {110, 0}, {105, 10}}, {3}};
    Underline underline{{{120, 10}, {30, 2}}, all, rgb(0x303030)};
    const Scene before = sceneOf({shadow, glyph, emoji, picture, path, underline});
    QVERIFY(sceneDamage(before, sceneOf({shadow, glyph, emoji, picture, path, underline})).isEmpty());
    Shadow blurred = shadow;
    blurred.blurRadius = 6;
    QVERIFY(!sceneDamage(before, sceneOf({blurred, glyph, emoji, picture, path, underline})).isEmpty());
    MonochromeSprite other = glyph;
    other.tile.x = 9; // (another glyph's tile, the same place)
    QCOMPARE(sceneDamage(before, sceneOf({shadow, other, emoji, picture, path, underline})), glyph.bounds);
    ColorSprite faded = emoji;
    faded.opacity = 0.5f;
    QCOMPARE(sceneDamage(before, sceneOf({shadow, glyph, faded, picture, path, underline})), emoji.bounds);
    Picture another = picture;
    another.image = ImageData::make(1, 1, {Pixel{1, 2, 3, 255}}); // (another image, the same pixels)
    QCOMPARE(sceneDamage(before, sceneOf({shadow, glyph, emoji, another, path, underline})), picture.bounds);
    PathPrimitive moved = path;
    moved.points[2] = {106, 10};
    QCOMPARE(sceneDamage(before, sceneOf({shadow, glyph, emoji, picture, moved, underline})), path.bounds);
    PathPrimitive evenOdd = path;
    evenOdd.fillRule = FillRule::EvenOdd;
    QCOMPARE(sceneDamage(before, sceneOf({shadow, glyph, emoji, picture, evenOdd, underline})), path.bounds);
    Underline wavy = underline;
    wavy.wavy = true;
    QCOMPARE(sceneDamage(before, sceneOf({shadow, glyph, emoji, picture, path, wavy})), underline.bounds);
}

QTEST_GUILESS_MAIN(TestAtramentScene)
#include "tst_atrament_scene.moc"
