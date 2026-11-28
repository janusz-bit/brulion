#include "docscan/detect.h"

#include <QLineF>
#include <QList>

#include <algorithm>
#include <cmath>

namespace brulion::docscan {

namespace {

/// Pixels the page's region is: 1 inside it, 0 outside, row by row.
using Mask = QList<quint8>;

/// The median brightness of the image's outermost two pixels all round.
int edgeMedian(const Gray &image)
{
    QList<quint8> values;
    for (int y = 0; y < image.height; ++y) {
        for (int x = 0; x < image.width; ++x) {
            const bool edge = x < 2 || y < 2 || x >= image.width - 2 || y >= image.height - 2;
            if (edge)
                values.append(image.at(x, y));
        }
    }
    std::nth_element(values.begin(), values.begin() + values.size() / 2, values.end());
    return values.at(values.size() / 2);
}

/// Each pixel's difference from `background`, and their histogram.
QList<quint8> differences(const Gray &image, int background, std::array<int, 256> &histogram)
{
    QList<quint8> out;
    out.reserve(image.pixels.size());
    histogram.fill(0);
    for (const char c : image.pixels) {
        const int d = std::abs(int(quint8(c)) - background);
        out.append(quint8(d));
        ++histogram[d];
    }
    return out;
}

/// What the background reaches from the image's edge over pixels outside `mask` (4-connected) stays
/// out; everything else — the page with its text and lines — is in.
Mask filled(const Mask &mask, int w, int h)
{
    Mask reached(mask.size(), 0);
    QList<int> queue;
    const auto visit = [&](int x, int y) {
        const int i = y * w + x;
        if (!mask.at(i) && !reached.at(i)) {
            reached[i] = 1;
            queue.append(i);
        }
    };
    for (int x = 0; x < w; ++x) {
        visit(x, 0);
        visit(x, h - 1);
    }
    for (int y = 0; y < h; ++y) {
        visit(0, y);
        visit(w - 1, y);
    }
    for (qsizetype q = 0; q < queue.size(); ++q) {
        const int x = queue.at(q) % w;
        const int y = queue.at(q) / w;
        if (x > 0)
            visit(x - 1, y);
        if (x + 1 < w)
            visit(x + 1, y);
        if (y > 0)
            visit(x, y - 1);
        if (y + 1 < h)
            visit(x, y + 1);
    }
    Mask out(mask.size(), 0);
    for (qsizetype i = 0; i < mask.size(); ++i)
        out[i] = reached.at(i) ? 0 : 1;
    return out;
}

/// The pixels (indices) of the region of `mask` that `start` is in (4-connected); each one marked
/// in `seen`.
QList<int> regionAt(const Mask &mask, int w, int h, int start, QList<quint8> &seen)
{
    QList<int> region{start};
    seen[start] = 1;
    for (qsizetype q = 0; q < region.size(); ++q) {
        const int x = region.at(q) % w;
        const int y = region.at(q) / w;
        const int next[4][2] = {{x - 1, y}, {x + 1, y}, {x, y - 1}, {x, y + 1}};
        for (const auto &n : next) {
            if (n[0] < 0 || n[1] < 0 || n[0] >= w || n[1] >= h)
                continue;
            const int i = n[1] * w + n[0];
            if (mask.at(i) && !seen.at(i)) {
                seen[i] = 1;
                region.append(i);
            }
        }
    }
    return region;
}

/// The largest region of `mask` (its pixels' indices); empty when there is none.
QList<int> largestRegion(const Mask &mask, int w, int h)
{
    QList<quint8> seen(mask.size(), 0);
    QList<int> best;
    for (int i = 0; i < int(mask.size()); ++i) {
        if (!mask.at(i) || seen.at(i))
            continue;
        QList<int> region = regionAt(mask, w, h, i, seen);
        if (region.size() > best.size())
            best = std::move(region);
    }
    return best;
}

/// The region's pixels with a neighbour outside it (or on the image's edge), and how many lie on
/// the image's edge.
QList<QPoint> edgePixels(const QList<int> &region, const Mask &inRegion, int w, int h, int *onImageEdge)
{
    QList<QPoint> out;
    *onImageEdge = 0;
    for (const int i : region) {
        const int x = i % w;
        const int y = i / w;
        const bool imageEdge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        *onImageEdge += imageEdge ? 1 : 0;
        if (imageEdge || !inRegion.at(i - 1) || !inRegion.at(i + 1) || !inRegion.at(i - w) || !inRegion.at(i + w))
            out.append({x, y});
    }
    return out;
}

double cross(QPointF o, QPointF a, QPointF b)
{
    return (a.x() - o.x()) * (b.y() - o.y()) - (a.y() - o.y()) * (b.x() - o.x());
}

/// The convex hull of the pixels' outer corners (Andrew's monotone chain), clockwise on the screen.
QList<QPointF> hullOf(const QList<QPoint> &pixels)
{
    QList<QPointF> points;
    points.reserve(pixels.size() * 4);
    for (const QPoint &p : pixels) {
        for (int c = 0; c < 4; ++c)
            points.append(QPointF(p.x() + (c & 1), p.y() + (c >> 1)));
    }
    std::sort(points.begin(), points.end(),
              [](QPointF a, QPointF b) { return a.x() < b.x() || (a.x() == b.x() && a.y() < b.y()); });
    points.erase(std::unique(points.begin(), points.end()), points.end());
    if (points.size() < 3)
        return points;
    QList<QPointF> hull(points.size() * 2);
    qsizetype k = 0;
    for (const QPointF &p : std::as_const(points)) {
        while (k >= 2 && cross(hull[k - 2], hull[k - 1], p) <= 0)
            --k;
        hull[k++] = p;
    }
    for (qsizetype i = points.size() - 2, lower = k + 1; i >= 0; --i) {
        while (k >= lower && cross(hull[k - 2], hull[k - 1], points[i]) <= 0)
            --k;
        hull[k++] = points[i];
    }
    hull.resize(k - 1);
    return hull;
}

double triangle(QPointF a, QPointF b, QPointF c)
{
    return std::abs(cross(a, b, c)) / 2;
}

/// The largest quadrilateral on the corners of the convex polygon `hull` (at least four): for each
/// first corner and opposite corner the best one on either side, each found by a pointer that
/// only moves on while the opposite corner does (the areas are unimodal on a convex polygon).
Quad largestQuad(const QList<QPointF> &hull)
{
    const int n = int(hull.size());
    const auto at = [&hull, n](int i) { return hull.at(i % n); };
    double best = -1;
    Quad out{};
    for (int i = 0; i < n; ++i) {
        int j = i + 1;
        int l = i + 3;
        for (int k = i + 2; k <= i + n - 2; ++k) {
            while (j + 1 < k && triangle(at(i), at(j + 1), at(k)) >= triangle(at(i), at(j), at(k)))
                ++j;
            l = std::max(l, k + 1);
            while (l + 1 < i + n && triangle(at(k), at(l + 1), at(i)) >= triangle(at(k), at(l), at(i)))
                ++l;
            const double a = triangle(at(i), at(j), at(k)) + triangle(at(k), at(l), at(i));
            if (a > best) {
                best = a;
                out = {at(i), at(j), at(k), at(l)};
            }
        }
    }
    return out;
}

/// A line through `point` along the unit vector `direction`.
struct Line {
    QPointF point;
    QPointF direction;
};

/// Where two lines meet; std::nullopt when they are (nearly) parallel.
std::optional<QPointF> meet(const Line &a, const Line &b)
{
    const double det = a.direction.x() * b.direction.y() - a.direction.y() * b.direction.x();
    if (std::abs(det) < 1e-6)
        return std::nullopt;
    const QPointF d = b.point - a.point;
    const double t = (d.x() * b.direction.y() - d.y() * b.direction.x()) / det;
    return a.point + a.direction * t;
}

/// The line that best fits `points` (total least squares: through their centre along the main
/// axis of their spread).
Line fitted(const QList<QPointF> &points)
{
    QPointF c;
    for (const QPointF &p : points)
        c += p / double(points.size());
    double sxx = 0;
    double sxy = 0;
    double syy = 0;
    for (const QPointF &p : points) {
        const QPointF d = p - c;
        sxx += d.x() * d.x();
        sxy += d.x() * d.y();
        syy += d.y() * d.y();
    }
    const double angle = std::atan2(2 * sxy, sxx - syy) / 2;
    return {c, QPointF(std::cos(angle), std::sin(angle))};
}

/// The side from `a` to `b` fitted again to the edge pixels near its middle part (their centres
/// moved half a pixel outwards, away from `centre`); the side as it is with too few of them.
Line sideLine(QPointF a, QPointF b, QPointF centre, const QList<QPoint> &edge)
{
    const QPointF along = b - a;
    const double len = std::hypot(along.x(), along.y());
    const QPointF u = along / len;
    QPointF normal(-u.y(), u.x());
    if (QPointF::dotProduct(normal, a - centre) < 0)
        normal = -normal;
    QList<QPointF> near;
    for (const QPoint &p : edge) {
        const QPointF q = QPointF(p) + QPointF(0.5, 0.5) - a;
        const double t = QPointF::dotProduct(q, u) / len;
        const double d = std::abs(QPointF::dotProduct(q, normal));
        if (t > 0.1 && t < 0.9 && d < 2.5)
            near.append(a + q + normal * 0.5);
    }
    if (near.size() < 8)
        return {a, u};
    return fitted(near);
}

/// The quad's corners where its sides fitted again meet (sideLine()); a corner that moves more
/// than three pixels that way stays where it was.
Quad refined(const Quad &quad, const QList<QPoint> &edge)
{
    QPointF centre;
    for (const QPointF &p : quad)
        centre += p / 4.0;
    std::array<Line, 4> sides;
    for (int s = 0; s < 4; ++s)
        sides[s] = sideLine(quad[s], quad[(s + 1) % 4], centre, edge);
    Quad out = quad;
    for (int c = 0; c < 4; ++c) {
        const std::optional<QPointF> p = meet(sides[(c + 3) % 4], sides[c]);
        if (p && QLineF(*p, quad[c]).length() <= 3)
            out[c] = *p;
    }
    return out;
}

/// The mask of what differs from the photo's edge (filled()), std::nullopt without contrast.
std::optional<Mask> pageMask(const Gray &work)
{
    std::array<int, 256> histogram{};
    const QList<quint8> diff = differences(work, edgeMedian(work), histogram);
    const int threshold = std::max(otsuThreshold(histogram), MinContrast);
    Mask mask(diff.size(), 0);
    qsizetype count = 0;
    for (qsizetype i = 0; i < diff.size(); ++i) {
        mask[i] = diff.at(i) > threshold ? 1 : 0;
        count += mask.at(i);
    }
    if (count == 0)
        return std::nullopt;
    return filled(mask, work.width, work.height);
}

/// The page's quad in the shrunk photo `work`, std::nullopt when there is none.
std::optional<Quad> quadIn(const Gray &work)
{
    const int w = work.width;
    const int h = work.height;
    const std::optional<Mask> mask = pageMask(work);
    if (!mask)
        return std::nullopt;
    const QList<int> region = largestRegion(*mask, w, h);
    if (region.size() < qsizetype(w) * h / 10)
        return std::nullopt;
    Mask inRegion(mask->size(), 0);
    for (const int i : region)
        inRegion[i] = 1;
    int onImageEdge = 0;
    const QList<QPoint> edge = edgePixels(region, inRegion, w, h, &onImageEdge);
    const QList<QPointF> hull = hullOf(edge);
    if (onImageEdge > (w + h) / 2 || hull.size() < 4)
        return std::nullopt;
    const Quad quad = largestQuad(hull);
    if (!isConvex(quad) || area(quad) < 0.85 * double(region.size()))
        return std::nullopt;
    return orderCorners(refined(quad, edge));
}

} // namespace

int otsuThreshold(const std::array<int, 256> &histogram)
{
    double total = 0;
    double sum = 0;
    for (int v = 0; v < 256; ++v) {
        total += histogram[v];
        sum += double(v) * histogram[v];
    }
    double below = 0;
    double sumBelow = 0;
    double best = -1;
    int threshold = 0;
    for (int t = 0; t < 256; ++t) {
        below += histogram[t];
        sumBelow += double(t) * histogram[t];
        const double above = total - below;
        if (below == 0 || above == 0)
            continue;
        const double meanBelow = sumBelow / below;
        const double meanAbove = (sum - sumBelow) / above;
        const double between = below * above * (meanBelow - meanAbove) * (meanBelow - meanAbove);
        if (between > best) {
            best = between;
            threshold = t;
        }
    }
    return threshold;
}

std::optional<Quad> detectDocument(const Gray &photo)
{
    if (photo.isNull() || std::min(photo.width, photo.height) < MinSide)
        return std::nullopt;
    const Gray work = blurred(blurred(shrunk(photo, WorkSide)));
    const std::optional<Quad> quad = quadIn(work);
    if (!quad)
        return std::nullopt;
    const double sx = double(photo.width) / work.width;
    const double sy = double(photo.height) / work.height;
    Quad out = *quad;
    for (QPointF &p : out)
        p = QPointF(p.x() * sx, p.y() * sy);
    return clamped(out, QSizeF(photo.width, photo.height));
}

} // namespace brulion::docscan
