#include "docscan/geometry.h"

#include <algorithm>
#include <cmath>

namespace brulion::docscan {

namespace {

/// The z of (b − a) × (c − b): > 0 a turn clockwise on the screen (y down).
double turn(QPointF a, QPointF b, QPointF c)
{
    const QPointF u = b - a;
    const QPointF v = c - b;
    return u.x() * v.y() - u.y() * v.x();
}

double length(QPointF v)
{
    return std::hypot(v.x(), v.y());
}

/// The 8 × 8 system `a` · x = `b` solved by Gaussian elimination with partial pivoting; false when
/// it is singular.
bool solve(std::array<std::array<double, 9>, 8> &a, std::array<double, 8> &x)
{
    constexpr int N = 8;
    for (int col = 0; col < N; ++col) {
        int pivot = col;
        for (int r = col + 1; r < N; ++r) {
            if (std::abs(a[r][col]) > std::abs(a[pivot][col]))
                pivot = r;
        }
        if (std::abs(a[pivot][col]) < 1e-12)
            return false;
        std::swap(a[col], a[pivot]);
        for (int r = col + 1; r < N; ++r) {
            const double f = a[r][col] / a[col][col];
            for (int c = col; c <= N; ++c)
                a[r][c] -= f * a[col][c];
        }
    }
    for (int r = N - 1; r >= 0; --r) {
        double sum = a[r][N];
        for (int c = r + 1; c < N; ++c)
            sum -= a[r][c] * x[c];
        x[r] = sum / a[r][r];
    }
    return true;
}

/// Three of the quad's corners lie on a line (or two are the same).
bool degenerate(const Quad &q)
{
    for (int skip = 0; skip < 4; ++skip) {
        const QPointF a = q[(skip + 1) % 4];
        const QPointF b = q[(skip + 2) % 4];
        const QPointF c = q[(skip + 3) % 4];
        if (std::abs(turn(a, b, c)) < 1e-9)
            return true;
    }
    return false;
}

} // namespace

Quad orderCorners(const Quad &points)
{
    QPointF centre;
    for (const QPointF &p : points)
        centre += p / 4.0;
    Quad out = points;
    std::sort(out.begin(), out.end(), [&centre](QPointF a, QPointF b) {
        return std::atan2(a.y() - centre.y(), a.x() - centre.x()) < std::atan2(b.y() - centre.y(), b.x() - centre.x());
    });
    const auto first = std::min_element(out.begin(), out.end(),
                                        [](QPointF a, QPointF b) { return a.x() + a.y() < b.x() + b.y(); });
    std::rotate(out.begin(), first, out.end());
    return out;
}

bool isConvex(const Quad &quad)
{
    int clockwise = 0;
    int anticlockwise = 0;
    for (int i = 0; i < 4; ++i) {
        const double t = turn(quad[i], quad[(i + 1) % 4], quad[(i + 2) % 4]);
        clockwise += t > 1e-9 ? 1 : 0;
        anticlockwise += t < -1e-9 ? 1 : 0;
    }
    return clockwise == 4 || anticlockwise == 4;
}

double area(const Quad &quad)
{
    double sum = 0;
    for (int i = 0; i < 4; ++i) {
        const QPointF a = quad[i];
        const QPointF b = quad[(i + 1) % 4];
        sum += a.x() * b.y() - b.x() * a.y();
    }
    return std::abs(sum) / 2;
}

Quad fullQuad(QSizeF size, double inset)
{
    const double f = std::clamp(inset, 0.0, 0.45);
    const double dx = size.width() * f;
    const double dy = size.height() * f;
    return {QPointF(dx, dy), QPointF(size.width() - dx, dy), QPointF(size.width() - dx, size.height() - dy),
            QPointF(dx, size.height() - dy)};
}

Quad clamped(const Quad &quad, QSizeF size)
{
    Quad out = quad;
    for (QPointF &p : out)
        p = QPointF(std::clamp(p.x(), 0.0, size.width()), std::clamp(p.y(), 0.0, size.height()));
    return out;
}

QSize straightenedSize(const Quad &quad, int maxSide)
{
    if (!isConvex(quad))
        return {};
    const double w = std::max(length(quad[1] - quad[0]), length(quad[2] - quad[3]));
    const double h = std::max(length(quad[3] - quad[0]), length(quad[2] - quad[1]));
    const double scale = std::min(1.0, std::max(maxSide, 1) / std::max(w, h));
    return {std::max(1, int(std::lround(w * scale))), std::max(1, int(std::lround(h * scale)))};
}

QPointF Homography::map(QPointF p) const
{
    const double w = m[6] * p.x() + m[7] * p.y() + m[8];
    return {(m[0] * p.x() + m[1] * p.y() + m[2]) / w, (m[3] * p.x() + m[4] * p.y() + m[5]) / w};
}

std::optional<Homography> Homography::inverted() const
{
    // The adjugate over the determinant.
    const auto &a = m;
    const double c0 = a[4] * a[8] - a[5] * a[7];
    const double c1 = a[5] * a[6] - a[3] * a[8];
    const double c2 = a[3] * a[7] - a[4] * a[6];
    const double det = a[0] * c0 + a[1] * c1 + a[2] * c2;
    if (std::abs(det) < 1e-15)
        return std::nullopt;
    Homography out;
    out.m = {c0,
             a[2] * a[7] - a[1] * a[8],
             a[1] * a[5] - a[2] * a[4],
             c1,
             a[0] * a[8] - a[2] * a[6],
             a[2] * a[3] - a[0] * a[5],
             c2,
             a[1] * a[6] - a[0] * a[7],
             a[0] * a[4] - a[1] * a[3]};
    for (double &v : out.m)
        v /= det;
    return out;
}

std::optional<Homography> homography(const Quad &from, const Quad &to)
{
    if (degenerate(from) || degenerate(to))
        return std::nullopt;
    // u = (h0 x + h1 y + h2) / (h6 x + h7 y + 1), v likewise with h3 … h5: two rows a pair.
    std::array<std::array<double, 9>, 8> a{};
    for (int i = 0; i < 4; ++i) {
        const double x = from[i].x();
        const double y = from[i].y();
        const double u = to[i].x();
        const double v = to[i].y();
        a[2 * i] = {x, y, 1, 0, 0, 0, -x * u, -y * u, u};
        a[2 * i + 1] = {0, 0, 0, x, y, 1, -x * v, -y * v, v};
    }
    std::array<double, 8> h{};
    if (!solve(a, h))
        return std::nullopt;
    Homography out;
    out.m = {h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1};
    return out;
}

} // namespace brulion::docscan
