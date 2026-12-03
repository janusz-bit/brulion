#include "pixels.h"

#include <miniz.h>

#include <algorithm>
#include <cmath>

namespace brulion::util {

namespace {

// One output pixel's taps along an axis: the first source index and the weights from it on.
struct Tap {
    int first = 0;
    std::vector<float> weights;
};

// The taps that take `from` samples to `to`: area averaging when making smaller (or the same),
// the two nearest centres' bilinear weights when making larger.
std::vector<Tap> tapsOf(int from, int to)
{
    std::vector<Tap> taps;
    taps.resize(std::size_t(to));
    const double k = double(from) / to;
    for (int i = 0; i < to; ++i) {
        Tap &tap = taps[std::size_t(i)];
        if (to <= from) {
            const double a = i * k, b = (i + 1) * k;
            const int first = int(std::floor(a));
            const int last = std::min(from - 1, int(std::ceil(b)) - 1);
            tap.first = first;
            for (int j = first; j <= last; ++j) {
                const double overlap = std::min(b, j + 1.0) - std::max(a, double(j));
                tap.weights.push_back(float(std::max(0.0, overlap) / k));
            }
        } else {
            const double c = (i + 0.5) * k - 0.5;
            int j0 = int(std::floor(c));
            const float f = float(c - j0);
            if (j0 < 0)
                tap = {0, {1.0f}};
            else if (j0 >= from - 1)
                tap = {from - 1, {1.0f}};
            else
                tap = {j0, {1.0f - f, f}};
        }
    }
    return taps;
}

// Resamples rows (`horizontal`) or columns of `src` (`w` × `h`, 4 channels) by `taps` into floats.
template<typename In>
std::vector<float> pass(const In *src, int w, int h, bool horizontal, const std::vector<Tap> &taps)
{
    const int outW = horizontal ? int(taps.size()) : w;
    const int outH = horizontal ? h : int(taps.size());
    std::vector<float> out(std::size_t(outW) * std::size_t(outH) * 4);
    for (int y = 0; y < outH; ++y) {
        for (int x = 0; x < outW; ++x) {
            const Tap &tap = taps[std::size_t(horizontal ? x : y)];
            float acc[4] = {0, 0, 0, 0};
            for (std::size_t t = 0; t < tap.weights.size(); ++t) {
                const int sx = horizontal ? tap.first + int(t) : x;
                const int sy = horizontal ? y : tap.first + int(t);
                const In *p = src + (std::size_t(sy) * std::size_t(w) + std::size_t(sx)) * 4;
                const float wgt = tap.weights[t];
                for (int c = 0; c < 4; ++c)
                    acc[c] += float(p[c]) * wgt;
            }
            float *o = out.data() + (std::size_t(y) * std::size_t(outW) + std::size_t(x)) * 4;
            for (int c = 0; c < 4; ++c)
                o[c] = acc[c];
        }
    }
    return out;
}

std::uint8_t toByte(float v)
{
    return std::uint8_t(std::clamp(int(std::lround(v)), 0, 255));
}

// Qt's qPremultiply for one channel.
std::uint8_t premultiply(std::uint32_t c, std::uint32_t a)
{
    std::uint32_t t = c * a;
    return std::uint8_t((t + (t >> 8) + 0x80) >> 8);
}

} // namespace

Pixels makePixels(int width, int height)
{
    Pixels p;
    p.width = std::max(1, width);
    p.height = std::max(1, height);
    p.rgba.assign(std::size_t(p.width) * std::size_t(p.height) * 4, 0);
    return p;
}

Pixels scaled(const Pixels &pixels, int width, int height)
{
    if (pixels.isNull() || width < 1 || height < 1)
        return {};
    if (width == pixels.width && height == pixels.height)
        return pixels;
    const std::vector<Tap> across = tapsOf(pixels.width, width);
    const std::vector<Tap> down = tapsOf(pixels.height, height);
    // The pass that leaves fewer pixels first (a photo fitted: the smaller buffer in between).
    const bool rowsFirst =
            std::size_t(width) * std::size_t(pixels.height) <= std::size_t(pixels.width) * std::size_t(height);
    std::vector<float> done;
    if (rowsFirst) {
        const std::vector<float> mid = pass(pixels.rgba.data(), pixels.width, pixels.height, true, across);
        done = pass(mid.data(), width, pixels.height, false, down);
    } else {
        const std::vector<float> mid = pass(pixels.rgba.data(), pixels.width, pixels.height, false, down);
        done = pass(mid.data(), pixels.width, height, true, across);
    }
    Pixels out = makePixels(width, height);
    for (std::size_t i = 0; i < out.rgba.size(); i += 4) {
        const std::uint8_t a = toByte(done[i + 3]);
        out.rgba[i + 3] = a;
        for (std::size_t c = 0; c < 3; ++c) // (premultiplied: no channel above the alpha)
            out.rgba[i + c] = std::min(a, toByte(done[i + c]));
    }
    return out;
}

void fittedSides(int width, int height, int maxSide, int *outWidth, int *outHeight)
{
    int w = width, h = height;
    if (maxSide > 0 && width > 0 && height > 0 && std::max(width, height) > maxSide) {
        // QSize::scaled(KeepAspectRatio): the side that fits exactly, the other rounded down.
        if (width >= height) {
            w = maxSide;
            h = std::max(1, int(std::int64_t(height) * maxSide / width));
        } else {
            h = maxSide;
            w = std::max(1, int(std::int64_t(width) * maxSide / height));
        }
    }
    *outWidth = w;
    *outHeight = h;
}

Pixels fitted(const Pixels &pixels, int maxSide)
{
    int w = 0, h = 0;
    fittedSides(pixels.width, pixels.height, maxSide, &w, &h);
    return scaled(pixels, w, h);
}

Pixels oriented(const Pixels &pixels, int orientation)
{
    if (pixels.isNull() || orientation < 2 || orientation > 8)
        return pixels;
    const int W = pixels.width, H = pixels.height;
    const bool sideways = orientation >= 5;
    Pixels out = makePixels(sideways ? H : W, sideways ? W : H);
    for (int y = 0; y < out.height; ++y) {
        for (int x = 0; x < out.width; ++x) {
            int sx = x, sy = y;
            switch (orientation) {
            case 2: sx = W - 1 - x; break;
            case 3: sx = W - 1 - x, sy = H - 1 - y; break;
            case 4: sy = H - 1 - y; break;
            case 5: sx = y, sy = x; break;
            case 6: sx = y, sy = H - 1 - x; break;
            case 7: sx = W - 1 - y, sy = H - 1 - x; break;
            case 8: sx = W - 1 - y, sy = x; break;
            default: break;
            }
            std::copy_n(pixels.at(sx, sy), 4, out.at(x, y));
        }
    }
    return out;
}

Pixels flattened(const Pixels &pixels, std::uint8_t red, std::uint8_t green, std::uint8_t blue)
{
    if (pixels.isNull())
        return pixels;
    Pixels out = pixels;
    const std::uint8_t ground[3] = {red, green, blue};
    for (std::size_t i = 0; i < out.rgba.size(); i += 4) {
        const std::uint32_t rest = 255u - out.rgba[i + 3];
        for (std::size_t c = 0; c < 3; ++c)
            out.rgba[i + c] =
                    std::uint8_t(std::min<std::uint32_t>(255, out.rgba[i + c] + (ground[c] * rest + 127) / 255));
        out.rgba[i + 3] = 255;
    }
    return out;
}

std::vector<std::uint8_t> grey(const Pixels &pixels)
{
    if (pixels.isNull())
        return {};
    // sRGB's transfer both ways: a byte to linear light, and linear light (4096 steps) to a byte.
    static const auto tables = [] {
        struct Tables {
            float linear[256];
            std::uint8_t encoded[4097];
        } t;
        for (int v = 0; v < 256; ++v) {
            const double c = v / 255.0;
            t.linear[v] = float(c <= 0.04045 ? c / 12.92 : std::pow((c + 0.055) / 1.055, 2.4));
        }
        for (int k = 0; k <= 4096; ++k) {
            const double l = k / 4096.0;
            const double c = l <= 0.0031308 ? l * 12.92 : 1.055 * std::pow(l, 1 / 2.4) - 0.055;
            t.encoded[k] = std::uint8_t(std::clamp(int(std::lround(c * 255)), 0, 255));
        }
        return t;
    }();
    const std::vector<std::uint8_t> straight = straightRgba(pixels);
    std::vector<std::uint8_t> out(std::size_t(pixels.width) * std::size_t(pixels.height));
    for (std::size_t i = 0; i < out.size(); ++i) {
        const std::uint8_t *p = straight.data() + i * 4;
        const float y = 0.2126f * tables.linear[p[0]] + 0.7152f * tables.linear[p[1]] + 0.0722f * tables.linear[p[2]];
        out[i] = tables.encoded[std::clamp(int(std::lround(y * 4096)), 0, 4096)];
    }
    return out;
}

std::vector<std::uint8_t> straightRgba(const Pixels &pixels)
{
    if (pixels.isNull())
        return {};
    std::vector<std::uint8_t> out = pixels.rgba;
    for (std::size_t i = 0; i < out.size(); i += 4) {
        const std::uint32_t a = out[i + 3];
        if (a == 255)
            continue;
        for (std::size_t c = 0; c < 3; ++c)
            out[i + c] = a == 0 ? 0 : std::uint8_t(std::min<std::uint32_t>(255, (out[i + c] * 255u + a / 2) / a));
    }
    return out;
}

std::vector<std::uint8_t> encodedPng(const Pixels &pixels)
{
    if (pixels.isNull())
        return {};
    std::vector<std::uint8_t> straight = straightRgba(pixels);
    bool opaque = true;
    for (std::size_t i = 3; i < straight.size() && opaque; i += 4)
        opaque = straight[i] == 255;
    int channels = 4;
    if (opaque) {
        // (RGB: a quarter smaller.)
        std::size_t to = 0;
        for (std::size_t i = 0; i < straight.size(); i += 4, to += 3)
            std::copy_n(straight.data() + i, 3, straight.data() + to);
        straight.resize(to);
        channels = 3;
    }
    std::size_t length = 0;
    void *png = tdefl_write_image_to_png_file_in_memory_ex(straight.data(), pixels.width, pixels.height, channels,
                                                           &length, MZ_DEFAULT_LEVEL, MZ_FALSE);
    if (!png)
        return {};
    const auto *bytes = static_cast<const std::uint8_t *>(png);
    std::vector<std::uint8_t> out(bytes, bytes + length);
    mz_free(png);
    return out;
}

Pixels fromStraightRgba(int width, int height, std::vector<std::uint8_t> rgba)
{
    if (width <= 0 || height <= 0 || rgba.size() != std::size_t(width) * std::size_t(height) * 4)
        return {};
    Pixels out;
    out.width = width;
    out.height = height;
    out.rgba = std::move(rgba);
    for (std::size_t i = 0; i < out.rgba.size(); i += 4) {
        const std::uint32_t a = out.rgba[i + 3];
        if (a == 255)
            continue;
        for (std::size_t c = 0; c < 3; ++c)
            out.rgba[i + c] = premultiply(out.rgba[i + c], a);
    }
    return out;
}

} // namespace brulion::util
