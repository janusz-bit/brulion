// The core module docscan (src/core/docscan): the page found on synthetic photos — a sheet with a
// grid, corner marks and lines of "text" drawn in perspective on a textured background, also dark on
// light, small, turned, near the edge — with its corners within a tolerance; no page where there is
// none (a plain or graded photo, a plate, a sheet filling the photo, one too small, a tiny photo);
// the perspective of four points, the corners' order, the straightened page with its marks where
// the sheet has them, and the scan's looks (the light of a lamp evened out, black and white).
#include "docscan/detect.h"
#include "docscan/geometry.h"
#include "docscan/raster.h"
#include "docscan/straighten.h"

#include <QTest>

#include <algorithm>
#include <cmath>

using namespace brulion::docscan;
using namespace Qt::StringLiterals;

namespace {

/// The sheet's size in its own units (A4 in millimetres).
constexpr QSizeF Sheet(210, 297);

/// Where the sheet's dark marks are (a square of 20 × 20 at each corner, 10 in from its edges).
QList<QRectF> marks()
{
    return {QRectF(10, 10, 20, 20), QRectF(180, 10, 20, 20), QRectF(180, 267, 20, 20), QRectF(10, 267, 20, 20)};
}

/// The sheet's brightness at the point `p` of it (its units), `ink` the darkness of its marks.
int sheetAt(QPointF p, int paper, int ink)
{
    for (const QRectF &m : marks()) {
        if (m.contains(p))
            return ink;
    }
    // Lines of "text": dashes of 4 units every 12, words of 30 with gaps.
    const bool textLine = p.y() > 50 && p.y() < 250 && std::fmod(p.y(), 12.0) < 3;
    const bool word = p.x() > 25 && p.x() < 185 && std::fmod(p.x(), 36.0) < 30;
    if (textLine && word)
        return ink + 30;
    // A light grid every 20 units.
    if (std::fmod(p.x(), 20.0) < 0.6 || std::fmod(p.y(), 20.0) < 0.6)
        return paper - 40;
    return paper;
}

/// The background's brightness at (x, y): `base` with a fixed texture (wood's grain, ± 12).
int backgroundAt(int x, int y, int base)
{
    const unsigned h = unsigned(x) * 73856093u ^ unsigned(y) * 19349663u;
    return base + int(h % 25) - 12 + int(6 * std::sin(x * 0.05 + y * 0.01));
}

struct Scene {
    QSize size{640, 480};
    Quad corners{};
    int background = 60;
    int paper = 235;
    int ink = 20;
};

/// A photo of the sheet lying at `scene.corners` (each pixel 3 × 3 samples).
Rgb photoOf(const Scene &scene)
{
    const std::optional<Homography> toSheet = homography(scene.corners, fullQuad(Sheet));
    Rgb out = Rgb::filled(scene.size.width(), scene.size.height(), 0);
    for (int y = 0; y < scene.size.height(); ++y) {
        for (int x = 0; x < scene.size.width(); ++x) {
            int sum = 0;
            for (int s = 0; s < 9; ++s) {
                const QPointF at(x + (s % 3 + 0.5) / 3, y + (s / 3 + 0.5) / 3);
                const QPointF p = toSheet->map(at);
                const bool on = p.x() >= 0 && p.y() >= 0 && p.x() < Sheet.width() && p.y() < Sheet.height();
                sum += on ? sheetAt(p, scene.paper, scene.ink) : backgroundAt(x, y, scene.background);
            }
            const int v = sum / 9;
            out.set(x, y, rgb(v, v - 4, v - 10)); // (a warm tint)
        }
    }
    return out;
}

double distance(QPointF a, QPointF b)
{
    return std::hypot(a.x() - b.x(), a.y() - b.y());
}

QString quadText(const Quad &q)
{
    QStringList parts;
    for (const QPointF &p : q)
        parts.append(u"(%1, %2)"_s.arg(p.x(), 0, 'f', 1).arg(p.y(), 0, 'f', 1));
    return parts.join(u' ');
}

/// The mean brightness of `image` in the rectangle `r` (fractions of its size).
double meanIn(const Gray &image, QRectF r)
{
    const int x0 = int(r.left() * image.width);
    const int x1 = std::max(x0 + 1, int(r.right() * image.width));
    const int y0 = int(r.top() * image.height);
    const int y1 = std::max(y0 + 1, int(r.bottom() * image.height));
    double sum = 0;
    for (int y = y0; y < y1; ++y) {
        for (int x = x0; x < x1; ++x)
            sum += image.at(x, y);
    }
    return sum / ((x1 - x0) * (y1 - y0));
}

/// The mark `m` of the sheet as a fraction of the sheet, shrunk by `inset` units on each side.
QRectF markFraction(const QRectF &m, double inset)
{
    const QRectF r = m.adjusted(inset, inset, -inset, -inset);
    return {r.x() / Sheet.width(), r.y() / Sheet.height(), r.width() / Sheet.width(), r.height() / Sheet.height()};
}

} // namespace

class TestDocscan : public QObject {
    Q_OBJECT

private Q_SLOTS:
    // ---- pixels -----------------------------------------------------------------------------

    void imagesOfPixels()
    {
        QVERIFY(Rgb::filled(0, 5, 0).isNull());
        QCOMPARE(Rgb::filled(0, 5, 0).height, 0);
        QCOMPARE(Gray::filled(5, 0, 0).width, 0);
        QVERIFY(Gray::filled(5, -1, 0).isNull());
        QVERIFY(Rgb().isNull());
        const Rgb colour = Rgb::filled(3, 2, rgb(300, -5, 128));
        QCOMPARE(colour.pixels.size(), 6);
        QCOMPARE(colour.at(2, 1), 0xffff0080u);
        QCOMPARE(red(colour.at(0, 0)), 255);
        QCOMPARE(green(colour.at(0, 0)), 0);
        QCOMPARE(blue(colour.at(0, 0)), 128);
        // qGray()'s weights.
        QCOMPARE(luma(rgb(255, 255, 255)), 255);
        QCOMPARE(luma(rgb(0, 0, 0)), 0);
        QCOMPARE(luma(rgb(255, 0, 0)), 87);
        QCOMPARE(luma(rgb(0, 255, 0)), 127);
        QCOMPARE(luma(rgb(0, 0, 255)), 39);
        const Gray gray = toGray(colour);
        QCOMPARE(gray.width, 3);
        QCOMPARE(gray.height, 2);
        QCOMPARE(int(gray.at(1, 1)), luma(rgb(255, 0, 128)));
        const Rgb back = toRgb(gray);
        QCOMPARE(back.at(1, 1), rgb(gray.at(1, 1), gray.at(1, 1), gray.at(1, 1)));
        QVERIFY(toGray(Rgb()).isNull());
        QVERIFY(toRgb(Gray()).isNull());
    }

    void shrinkingAndSampling()
    {
        // A 4 × 2 image: left half 0, right half 200.
        Gray g = Gray::filled(4, 2, 0);
        for (int y = 0; y < 2; ++y) {
            g.set(2, y, 200);
            g.set(3, y, 200);
        }
        const Gray half = shrunk(g, 2);
        QCOMPARE(half.width, 2);
        QCOMPARE(half.height, 1);
        QCOMPARE(int(half.at(0, 0)), 0);
        QCOMPARE(int(half.at(1, 0)), 200);
        QCOMPARE(shrunk(g, 4).pixels, g.pixels); // (small enough already)
        QCOMPARE(shrunk(g, 0).width, 1);         // (at least one pixel a side)
        QVERIFY(shrunk(Gray(), 10).isNull());
        // A malformed image (a size, no pixels) stays as it is, whatever its size.
        Gray hollow;
        hollow.width = 40;
        hollow.height = 40;
        QVERIFY(shrunk(hollow, 2).isNull());
        // An odd size: means of what each pixel covers.
        Gray odd = Gray::filled(5, 3, 90);
        odd.set(4, 2, 0);
        const Gray small = shrunk(odd, 2);
        QCOMPARE(small.width, 2);
        QCOMPARE(small.height, 1);
        QCOMPARE(int(small.at(0, 0)), 90);
        QCOMPARE(int(small.at(1, 0)), 80); // columns 2 … 4: (90 × 8 + 0) / 9
        // Between the centres of pixels 1 and 2 (x = 2): half way.
        QCOMPARE(sample(g, 2.0, 1.0), 100.0);
        QCOMPARE(sample(g, 1.5, 1.0), 0.0);
        QCOMPARE(sample(g, 2.5, 0.5), 200.0);
        QCOMPARE(sample(g, 2.25, 1.0), 150.0);
        // Outside: the nearest edge pixel.
        QCOMPARE(sample(g, -10, -10), 0.0);
        QCOMPARE(sample(g, 50, 50), 200.0);
        // Colour per channel.
        Rgb c = Rgb::filled(2, 1, rgb(0, 100, 200));
        c.set(1, 0, rgb(100, 200, 0));
        QCOMPARE(sample(c, 1.0, 0.5), rgb(50, 150, 100));
        // The blur keeps a flat image and spreads a dot.
        QCOMPARE(blurred(Gray::filled(4, 4, 77)).pixels, Gray::filled(4, 4, 77).pixels);
        Gray dot = Gray::filled(3, 3, 0);
        dot.set(1, 1, 90);
        const Gray spread = blurred(dot);
        QCOMPARE(int(spread.at(0, 0)), 10);
        QCOMPARE(int(spread.at(1, 1)), 10);
        QCOMPARE(int(spread.at(2, 2)), 10);
    }

    // ---- geometry ---------------------------------------------------------------------------

    void cornersInOrder_data()
    {
        QTest::addColumn<int>("rotation");
        for (int r = 0; r < 4; ++r)
            QTest::addRow("shifted %d", r) << r;
    }

    void cornersInOrder()
    {
        QFETCH(int, rotation);
        const Quad expected{QPointF(12, 10), QPointF(300, 30), QPointF(280, 400), QPointF(20, 380)};
        Quad shuffled{expected[2], expected[0], expected[3], expected[1]};
        std::rotate(shuffled.begin(), shuffled.begin() + rotation, shuffled.end());
        QCOMPARE(orderCorners(shuffled), expected);
        // Anticlockwise as given: clockwise again.
        const Quad reversed{expected[0], expected[3], expected[2], expected[1]};
        QCOMPARE(orderCorners(reversed), expected);
    }

    void convexAndArea()
    {
        const Quad square{QPointF(0, 0), QPointF(10, 0), QPointF(10, 10), QPointF(0, 10)};
        QVERIFY(isConvex(square));
        QCOMPARE(area(square), 100.0);
        const Quad anticlockwise{square[0], square[3], square[2], square[1]};
        QVERIFY(isConvex(anticlockwise));
        QCOMPARE(area(anticlockwise), 100.0);
        // A bow tie, a dent, a flat one, a corner twice.
        QVERIFY(!isConvex({QPointF(0, 0), QPointF(10, 10), QPointF(10, 0), QPointF(0, 10)}));
        QVERIFY(!isConvex({QPointF(0, 0), QPointF(10, 0), QPointF(3, 3), QPointF(0, 10)}));
        QVERIFY(!isConvex({QPointF(0, 0), QPointF(5, 0), QPointF(10, 0), QPointF(20, 0)}));
        QVERIFY(!isConvex({QPointF(0, 0), QPointF(0, 0), QPointF(10, 10), QPointF(0, 10)}));
        QCOMPARE(area({QPointF(0, 0), QPointF(5, 0), QPointF(10, 0), QPointF(20, 0)}), 0.0);
        QCOMPARE(area({QPointF(0, 0), QPointF(4, 0), QPointF(4, 3), QPointF(4, 3)}), 6.0);
    }

    void fullAndClamped()
    {
        QCOMPARE(fullQuad(QSizeF(200, 100)),
                 (Quad{QPointF(0, 0), QPointF(200, 0), QPointF(200, 100), QPointF(0, 100)}));
        QCOMPARE(fullQuad(QSizeF(200, 100), 0.1),
                 (Quad{QPointF(20, 10), QPointF(180, 10), QPointF(180, 90), QPointF(20, 90)}));
        // At most 0.45 in, never outside.
        QCOMPARE(fullQuad(QSizeF(100, 100), 0.9)[0], QPointF(45, 45));
        QCOMPARE(fullQuad(QSizeF(100, 100), -1)[2], QPointF(100, 100));
        const Quad out{QPointF(-5, 3), QPointF(250, -1), QPointF(120, 140), QPointF(7, 99)};
        QCOMPARE(clamped(out, QSizeF(200, 100)),
                 (Quad{QPointF(0, 3), QPointF(200, 0), QPointF(120, 100), QPointF(7, 99)}));
    }

    void straightenedSizes()
    {
        // The longer of each pair of sides.
        const Quad q{QPointF(0, 0), QPointF(100, 0), QPointF(110, 210), QPointF(-10, 200)};
        const QSize s = straightenedSize(q, 10000);
        QCOMPARE(s.width(), 120);
        QCOMPARE(s.height(), int(std::lround(std::hypot(10.0, 210.0))));
        // Scaled down to the longest side asked for, never up.
        QCOMPARE(straightenedSize(fullQuad(QSizeF(400, 200)), 100), QSize(100, 50));
        QCOMPARE(straightenedSize(fullQuad(QSizeF(40, 20)), 100), QSize(40, 20));
        QCOMPARE(straightenedSize(fullQuad(QSizeF(1000, 1)), 10), QSize(10, 1));
        QCOMPARE(straightenedSize(fullQuad(QSizeF(1, 1000)), 10), QSize(1, 10));
        QVERIFY(straightenedSize({QPointF(0, 0), QPointF(10, 10), QPointF(10, 0), QPointF(0, 10)}, 100).isEmpty());
    }

    void perspectiveOfFourPoints()
    {
        const Quad from = fullQuad(QSizeF(100, 100));
        const Quad to{QPointF(10, 20), QPointF(200, 5), QPointF(230, 260), QPointF(-15, 190)};
        const std::optional<Homography> h = homography(from, to);
        QVERIFY(h);
        for (int i = 0; i < 4; ++i)
            QVERIFY2(distance(h->map(from[i]), to[i]) < 1e-9, qPrintable(QString::number(i)));
        // The square's centre goes where the quad's diagonals cross (a perspective keeps lines).
        const QPointF c = h->map(QPointF(50, 50));
        const auto onLine = [](QPointF a, QPointF b, QPointF p) {
            return std::abs((b.x() - a.x()) * (p.y() - a.y()) - (b.y() - a.y()) * (p.x() - a.x()));
        };
        QVERIFY(onLine(to[0], to[2], c) < 1e-6);
        QVERIFY(onLine(to[1], to[3], c) < 1e-6);
        // And back.
        const std::optional<Homography> back = h->inverted();
        QVERIFY(back);
        for (const QPointF p : {QPointF(3, 7), QPointF(77, 41), QPointF(100, 0)})
            QVERIFY(distance(back->map(h->map(p)), p) < 1e-9);
        // The identity by default; a plain scale.
        QCOMPARE(Homography().map(QPointF(3, 4)), QPointF(3, 4));
        const std::optional<Homography> twice = homography(from, fullQuad(QSizeF(200, 300)));
        QVERIFY(twice);
        QVERIFY(distance(twice->map(QPointF(10, 10)), QPointF(20, 30)) < 1e-9);
        // None for three corners on a line, nor for a corner twice; a singular matrix has no inverse.
        QVERIFY(!homography(from, {QPointF(0, 0), QPointF(5, 5), QPointF(10, 10), QPointF(0, 10)}));
        QVERIFY(!homography({from[0], from[0], from[2], from[3]}, to));
        Homography flat;
        flat.m = {1, 2, 3, 2, 4, 6, 0, 0, 1};
        QVERIFY(!flat.inverted());
    }

    // ---- finding the page -------------------------------------------------------------------

    void otsuSplitsTwoClasses()
    {
        std::array<int, 256> h{};
        QCOMPARE(otsuThreshold(h), 0);
        h[40] = 100;
        h[45] = 50;
        h[200] = 80;
        h[210] = 90;
        const int t = otsuThreshold(h);
        QVERIFY2(t >= 45 && t < 200, qPrintable(QString::number(t)));
        std::array<int, 256> one{};
        one[128] = 10;
        QCOMPARE(otsuThreshold(one), 0); // (one class: nothing splits it)
    }

    void findsThePage_data()
    {
        QTest::addColumn<QSize>("size");
        QTest::addColumn<Quad>("corners");
        QTest::addColumn<int>("background");
        QTest::addColumn<int>("paper");
        QTest::addColumn<int>("ink");
        QTest::addRow("straight") << QSize(640, 480)
                                  << Quad{QPointF(200, 60), QPointF(440, 60), QPointF(440, 420), QPointF(200, 420)}
                                  << 60 << 235 << 20;
        QTest::addRow("perspective") << QSize(640, 480)
                                     << Quad{QPointF(180, 50), QPointF(470, 70), QPointF(520, 440), QPointF(130, 410)}
                                     << 70 << 230 << 25;
        QTest::addRow("turned 30°") << QSize(800, 800)
                                    << Quad{QPointF(330, 120), QPointF(590, 270), QPointF(370, 650), QPointF(110, 500)}
                                    << 50 << 240 << 30;
        QTest::addRow("portrait photo") << QSize(
                1200, 1600) << Quad{QPointF(170, 210), QPointF(1050, 160), QPointF(1100, 1400), QPointF(120, 1450)}
                                        << 90 << 225 << 30;
        QTest::addRow("dark cover on a light desk")
                << QSize(640, 480) << Quad{QPointF(150, 80), QPointF(480, 100), QPointF(470, 400), QPointF(160, 420)}
                << 220 << 50 << 10;
        QTest::addRow("a sixth of the photo")
                << QSize(640, 480) << Quad{QPointF(220, 120), QPointF(420, 130), QPointF(410, 370), QPointF(215, 365)}
                << 60 << 235 << 20;
        QTest::addRow("near the edge") << QSize(640, 480)
                                       << Quad{QPointF(6, 8), QPointF(400, 4), QPointF(410, 470), QPointF(4, 474)} << 60
                                       << 235 << 20;
        QTest::addRow("small photo") << QSize(120, 90)
                                     << Quad{QPointF(30, 10), QPointF(90, 14), QPointF(86, 80), QPointF(28, 78)} << 60
                                     << 235 << 20;
    }

    void findsThePage()
    {
        QFETCH(QSize, size);
        QFETCH(Quad, corners);
        QFETCH(int, background);
        QFETCH(int, paper);
        QFETCH(int, ink);
        const Rgb photo = photoOf({size, corners, background, paper, ink});
        const std::optional<Quad> found = detectDocument(toGray(photo));
        QVERIFY2(found, "no page found");
        // Within 1.5 % of the photo's longer side (two pixels for the small one).
        const double tolerance = std::max(2.0, 0.015 * std::max(size.width(), size.height()));
        for (int i = 0; i < 4; ++i) {
            QVERIFY2(distance(found->at(i), corners[i]) <= tolerance,
                     qPrintable(u"corner %1: found %2, drawn %3"_s.arg(i).arg(quadText(*found), quadText(corners))));
        }
    }

    void noPageWhereThereIsNone_data()
    {
        QTest::addColumn<int>("kind");
        QTest::addRow("plain") << 0;
        QTest::addRow("graded") << 1;
        QTest::addRow("a plate") << 2;
        QTest::addRow("filling the photo") << 3;
        QTest::addRow("too small a sheet") << 4;
        QTest::addRow("a thin band") << 5;
    }

    void noPageWhereThereIsNone()
    {
        QFETCH(int, kind);
        constexpr int W = 400;
        constexpr int H = 300;
        Gray g = Gray::filled(W, H, 0);
        for (int y = 0; y < H; ++y) {
            for (int x = 0; x < W; ++x) {
                const double dx = x - 200.0;
                const double dy = y - 150.0;
                int v = backgroundAt(x, y, 100);
                if (kind == 1)
                    v = 20 + x * 200 / W;
                else if (kind == 2 && dx * dx + dy * dy < 120.0 * 120.0)
                    v = 230;
                else if (kind == 3)
                    v = 230 - (x % 40 < 2 ? 100 : 0);
                else if (kind == 4 && std::abs(dx) < 30 && std::abs(dy) < 40)
                    v = 230;
                else if (kind == 5 && std::abs(dy) < 6)
                    v = 230;
                g.set(x, y, quint8(std::clamp(v, 0, 255)));
            }
        }
        const std::optional<Quad> found = detectDocument(g);
        QVERIFY2(!found, qPrintable(found ? quadText(*found) : QString()));
    }

    void tinyOrEmptyPhotos()
    {
        QVERIFY(!detectDocument(Gray()));
        QVERIFY(!detectDocument(Gray::filled(10, 10, 200)));
        QVERIFY(!detectDocument(Gray::filled(1, 1000, 200)));
        // A sheet on a photo of exactly MinSide: looked at, not crashing.
        Gray g = Gray::filled(MinSide, MinSide, 40);
        for (int y = 3; y < 13; ++y) {
            for (int x = 3; x < 13; ++x)
                g.set(x, y, 230);
        }
        const std::optional<Quad> found = detectDocument(g);
        QVERIFY(found);
        QVERIFY(distance(found->at(0), QPointF(3, 3)) < 1.5);
        QVERIFY(distance(found->at(2), QPointF(13, 13)) < 1.5);
        // One pixel smaller: not looked at.
        QVERIFY(!detectDocument(Gray::filled(MinSide - 1, 40, 40)));
    }

    // ---- straightening and looks ------------------------------------------------------------

    void straightensTheSheet()
    {
        const Quad corners{QPointF(200, 40), QPointF(430, 55), QPointF(450, 440), QPointF(180, 430)};
        const Rgb photo = photoOf({QSize(640, 480), corners, 60, 235, 20});
        const std::optional<Quad> found = detectDocument(toGray(photo));
        QVERIFY(found);
        const Rgb page = straighten(photo, *found, 1000);
        QVERIFY(!page.isNull());
        QCOMPARE(QSize(page.width, page.height), straightenedSize(*found, 1000));
        // Roughly the sheet's proportions (the longer sides of a perspective overshoot a little).
        const double aspect = double(page.height) / page.width;
        QVERIFY2(std::abs(aspect - Sheet.height() / Sheet.width()) < 0.15, qPrintable(QString::number(aspect)));
        const Gray g = toGray(page);
        // Each corner's mark dark where the sheet has it, the paper beside it light.
        for (const QRectF &m : marks()) {
            const double inMark = meanIn(g, markFraction(m, 4));
            QVERIFY2(inMark < 70, qPrintable(u"mark at %1, %2: %3"_s.arg(m.x()).arg(m.y()).arg(inMark)));
        }
        QVERIFY(meanIn(g, markFraction(QRectF(90, 25, 20, 15), 2)) > 180);
        // The same with the sheet's own corners: the marks as sharp.
        const Rgb exact = straighten(photo, corners, 1000);
        QVERIFY(meanIn(toGray(exact), markFraction(marks().at(2), 2)) < 60);
        // Nothing for a quad that is no page, nor of no photo.
        QVERIFY(straighten(photo, {QPointF(0, 0), QPointF(10, 10), QPointF(10, 0), QPointF(0, 10)}).isNull());
        QVERIFY(straighten(Rgb(), corners).isNull());
        // Every column of the page sampled: the paper at its left and right edges.
        const Gray edges = toGray(exact);
        QVERIFY(edges.at(0, edges.height / 2) > 150);
        QVERIFY(edges.at(edges.width - 1, edges.height / 2) > 150);
        // At most the size asked for.
        const Rgb small = straighten(photo, corners, 100);
        QCOMPARE(std::max(small.width, small.height), 100);
    }

    void looksOfAScan()
    {
        // A page lit from the left: paper from 250 down to 150, ink dark, a grid line.
        constexpr int W = 300;
        constexpr int H = 200;
        Rgb page = Rgb::filled(W, H, 0);
        for (int y = 0; y < H; ++y) {
            for (int x = 0; x < W; ++x) {
                const int light = 250 - x / 3;
                const bool ink = (y > 50 && y < 56 && x > 30 && x < 270) || (x > 140 && x < 146 && y > 80 && y < 180);
                const int v = ink ? light / 5 : light;
                page.set(x, y, rgb(v, v, v - 20));
            }
        }
        QCOMPARE(applyLook(page, Look::Original).pixels, page.pixels);
        const Gray doc = toGray(applyLook(page, Look::Document));
        // The paper as light on both sides, the ink still dark.
        const double left = meanIn(doc, QRectF(0.02, 0.8, 0.1, 0.1));
        const double right = meanIn(doc, QRectF(0.88, 0.8, 0.1, 0.1));
        QVERIFY2(left > 225 && right > 225, qPrintable(u"%1 %2"_s.arg(left).arg(right)));
        QVERIFY(std::abs(left - right) < 20);
        QVERIFY(meanIn(doc, QRectF(140.0 / W, 0.5, 5.0 / W, 0.3)) < 90);
        QVERIFY(meanIn(doc, QRectF(0.85, 52.0 / H, 0.03, 3.0 / H)) < 90);
        // Black and white: nothing else, ink black, paper white.
        const Gray bw = toGray(applyLook(page, Look::BlackWhite));
        for (const char c : bw.pixels)
            QVERIFY(quint8(c) == 0 || quint8(c) == 255);
        QCOMPARE(int(bw.at(143, 120)), 0);
        QCOMPARE(int(bw.at(280, 20)), 255);
        QCOMPARE(int(bw.at(10, 190)), 255);
        // The light behind the page follows the lamp, not the ink.
        const Gray light = paperLight(toGray(page));
        QVERIFY(light.at(143, 120) > 150);
        QVERIFY(light.at(10, 100) > light.at(290, 100));
        QVERIFY(paperLight(Gray()).isNull());
        // The light reaches the page's last columns and rows (blocks rounded up).
        Gray edgeLit = Gray::filled(30, 30, 100);
        for (int y = 0; y < 30; ++y) {
            for (int x = 22; x < 30; ++x)
                edgeLit.set(x, y, 250);
        }
        QVERIFY(paperLight(edgeLit).at(29, 15) > 200);
        // A pixel brighter than the light around it is white, not wrapped round to black.
        Gray spot = Gray::filled(40, 40, 100);
        spot.set(20, 20, 255);
        QCOMPARE(int(evenedOut(spot).at(20, 20)), 255);
        // A white page stays white (nothing is darkest).
        for (const char c : evenedOut(Gray::filled(10, 10, 255)).pixels)
            QCOMPARE(int(quint8(c)), 255);
        QVERIFY(evenedOut(Gray()).isNull());
        QVERIFY(applyLook(Rgb(), Look::Document).isNull());
    }

    void lookNames()
    {
        for (const Look look : {Look::Original, Look::Document, Look::BlackWhite})
            QCOMPARE(lookNamed(lookName(look)), look);
        QCOMPARE(lookName(Look::Document), u"document");
        QCOMPARE(lookName(Look::BlackWhite), u"blackwhite");
        QCOMPARE(lookName(Look::Original), u"original");
        QVERIFY(!lookNamed(u"sepia"));
        QVERIFY(!lookNamed(u""));
    }
};

QTEST_GUILESS_MAIN(TestDocscan)
#include "tst_docscan.moc"
