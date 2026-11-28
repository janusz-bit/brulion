#include "docscan/raster.h"

#include <algorithm>
#include <cmath>

namespace brulion::docscan {

namespace {

/// A width × height image of `Image` with every element of its buffer `fill` (null for no size).
template<typename Image, typename Element>
Image filledImage(int width, int height, Element fill)
{
    Image out;
    if (width > 0 && height > 0) {
        out.width = width;
        out.height = height;
        out.pixels.fill(fill, qsizetype(width) * height);
    }
    return out;
}

} // namespace

Rgb Rgb::filled(int width, int height, quint32 fill)
{
    return filledImage<Rgb>(width, height, fill);
}

Gray Gray::filled(int width, int height, quint8 fill)
{
    return filledImage<Gray>(width, height, char(fill));
}

quint32 rgb(int r, int g, int b)
{
    const auto c = [](int v) { return quint32(std::clamp(v, 0, 255)); };
    return 0xff000000u | (c(r) << 16) | (c(g) << 8) | c(b);
}

int luma(quint32 p)
{
    // (11, 16, 5) / 32: qGray()'s weights.
    return (red(p) * 11 + green(p) * 16 + blue(p) * 5) / 32;
}

Gray toGray(const Rgb &image)
{
    if (image.isNull())
        return {};
    Gray out = Gray::filled(image.width, image.height, 0);
    char *to = out.pixels.data();
    for (const quint32 p : image.pixels)
        *to++ = char(luma(p));
    return out;
}

Rgb toRgb(const Gray &image)
{
    if (image.isNull())
        return {};
    Rgb out = Rgb::filled(image.width, image.height, 0);
    quint32 *to = out.pixels.data();
    for (const char c : image.pixels) {
        const int v = quint8(c);
        *to++ = rgb(v, v, v);
    }
    return out;
}

Gray shrunk(const Gray &image, int maxSide)
{
    const int longer = std::max(image.width, image.height);
    if (image.isNull() || longer <= std::max(maxSide, 1))
        return image;
    const double scale = double(longer) / std::max(maxSide, 1);
    const int w = std::max(1, int(std::lround(image.width / scale)));
    const int h = std::max(1, int(std::lround(image.height / scale)));
    Gray out = Gray::filled(w, h, 0);
    for (int y = 0; y < h; ++y) {
        const int y0 = y * image.height / h;
        const int y1 = std::max(y0 + 1, (y + 1) * image.height / h);
        for (int x = 0; x < w; ++x) {
            const int x0 = x * image.width / w;
            const int x1 = std::max(x0 + 1, (x + 1) * image.width / w);
            int sum = 0;
            for (int sy = y0; sy < y1; ++sy) {
                for (int sx = x0; sx < x1; ++sx)
                    sum += image.at(sx, sy);
            }
            out.set(x, y, quint8(sum / ((y1 - y0) * (x1 - x0))));
        }
    }
    return out;
}

Gray blurred(const Gray &image)
{
    Gray out = image;
    const int w = image.width;
    const int h = image.height;
    for (int y = 0; y < h; ++y) {
        for (int x = 0; x < w; ++x) {
            int sum = 0;
            for (int dy = -1; dy <= 1; ++dy) {
                for (int dx = -1; dx <= 1; ++dx)
                    sum += image.at(std::clamp(x + dx, 0, w - 1), std::clamp(y + dy, 0, h - 1));
            }
            out.set(x, y, quint8(sum / 9));
        }
    }
    return out;
}

namespace {

/// The four pixels around (x, y) (pixel centres at +0.5) and the weights of the right and lower
/// ones, clamped to the image.
struct Neighbours {
    int x0, x1, y0, y1;
    double fx, fy;
};

Neighbours neighbours(int width, int height, double x, double y)
{
    const double px = std::clamp(x - 0.5, 0.0, double(width - 1));
    const double py = std::clamp(y - 0.5, 0.0, double(height - 1));
    const int x0 = int(px);
    const int y0 = int(py);
    return {x0, std::min(x0 + 1, width - 1), y0, std::min(y0 + 1, height - 1), px - x0, py - y0};
}

double mix(double a, double b, double c, double d, const Neighbours &n)
{
    return (a * (1 - n.fx) + b * n.fx) * (1 - n.fy) + (c * (1 - n.fx) + d * n.fx) * n.fy;
}

} // namespace

double sample(const Gray &image, double x, double y)
{
    const Neighbours n = neighbours(image.width, image.height, x, y);
    return mix(image.at(n.x0, n.y0), image.at(n.x1, n.y0), image.at(n.x0, n.y1), image.at(n.x1, n.y1), n);
}

quint32 sample(const Rgb &image, double x, double y)
{
    const Neighbours n = neighbours(image.width, image.height, x, y);
    const quint32 a = image.at(n.x0, n.y0);
    const quint32 b = image.at(n.x1, n.y0);
    const quint32 c = image.at(n.x0, n.y1);
    const quint32 d = image.at(n.x1, n.y1);
    const auto channel = [&](int (*of)(quint32)) { return int(std::lround(mix(of(a), of(b), of(c), of(d), n))); };
    return rgb(channel(red), channel(green), channel(blue));
}

} // namespace brulion::docscan
