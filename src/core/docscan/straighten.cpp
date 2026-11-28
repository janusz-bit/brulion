#include "docscan/straighten.h"

#include "docscan/detect.h"

#include <algorithm>
#include <cmath>

namespace brulion::docscan {

Rgb straighten(const Rgb &photo, const Quad &corners, int maxSide)
{
    const QSize size = straightenedSize(corners, maxSide);
    if (photo.isNull() || size.isEmpty())
        return {};
    const std::optional<Homography> toPhoto = homography(fullQuad(QSizeF(size)), corners);
    if (!toPhoto)
        return {};
    Rgb out = Rgb::filled(size.width(), size.height(), 0);
    for (int y = 0; y < size.height(); ++y) {
        for (int x = 0; x < size.width(); ++x) {
            const QPointF p = toPhoto->map(QPointF(x + 0.5, y + 0.5));
            out.set(x, y, sample(photo, p.x(), p.y()));
        }
    }
    return out;
}

QStringView lookName(Look look)
{
    switch (look) {
    case Look::Original: return u"original";
    case Look::Document: return u"document";
    case Look::BlackWhite: return u"blackwhite";
    }
    return u"original";
}

std::optional<Look> lookNamed(QStringView name)
{
    for (const Look look : {Look::Original, Look::Document, Look::BlackWhite}) {
        if (lookName(look) == name)
            return look;
    }
    return std::nullopt;
}

Gray paperLight(const Gray &page)
{
    if (page.isNull())
        return {};
    const int block = std::max(4, std::max(page.width, page.height) / 40);
    const int bw = (page.width + block - 1) / block;
    const int bh = (page.height + block - 1) / block;
    Gray blocks = Gray::filled(bw, bh, 0);
    for (int y = 0; y < page.height; ++y) {
        for (int x = 0; x < page.width; ++x) {
            const quint8 v = page.at(x, y);
            if (v > blocks.at(x / block, y / block))
                blocks.set(x / block, y / block, v);
        }
    }
    blocks = blurred(blurred(blocks));
    Gray out = Gray::filled(page.width, page.height, 0);
    for (int y = 0; y < page.height; ++y) {
        for (int x = 0; x < page.width; ++x)
            out.set(x, y, quint8(std::lround(sample(blocks, (x + 0.5) / block, (y + 0.5) / block))));
    }
    return out;
}

Gray evenedOut(const Gray &page)
{
    const Gray light = paperLight(page);
    if (light.isNull())
        return {};
    Gray out = page;
    std::array<int, 256> histogram{};
    for (qsizetype i = 0; i < page.pixels.size(); ++i) {
        const int v = std::min(255, quint8(page.pixels.at(i)) * 255 / std::max<int>(quint8(light.pixels.at(i)), 1));
        out.pixels[i] = char(v);
        ++histogram[v];
    }
    // The darkest percent becomes black, the rest spread over the range.
    const qsizetype percent = page.pixels.size() / 100;
    int dark = 0;
    for (qsizetype seen = histogram[0]; seen <= percent && dark < 254; seen += histogram[dark])
        ++dark;
    for (char &c : out.pixels)
        c = char(std::clamp((quint8(c) - dark) * 255 / (255 - dark), 0, 255));
    return out;
}

Rgb applyLook(const Rgb &page, Look look)
{
    if (look == Look::Original || page.isNull())
        return page;
    Gray even = evenedOut(toGray(page));
    if (look == Look::BlackWhite) {
        std::array<int, 256> histogram{};
        for (const char c : even.pixels)
            ++histogram[quint8(c)];
        const int threshold = std::clamp(otsuThreshold(histogram), 100, 220);
        for (char &c : even.pixels)
            c = char(quint8(c) > threshold ? 255 : 0);
    }
    return toRgb(even);
}

} // namespace brulion::docscan
