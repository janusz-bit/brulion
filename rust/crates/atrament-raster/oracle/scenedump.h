#pragma once

// The C++ oracle's side of atrament-rs's golden harness (rust/crates/atrament-raster/tests/
// goldens.rs): a scene, the atlas pages it reads and the pictures it shows, written to a file
// the Rust renderer reads back and draws; the C++ CPU renderer's pixels beside it as a PNG.
//
// The format ("ATSC", version 1, little-endian): width, height (i32), the clear colour (4 f32),
// the damage (u8 present, then 4 f32), the atlas pages (u32 count; each: u8 kind, i32 width,
// height, the dirty rectangle's i32 x, y, w, h and its bytes — the rest of a page is zero), the
// pictures (u32 count; each: i32 width, height, u32 pixel count, the pixels' bytes), the
// primitives (u32 count; each: u8 kind, its fields in scene.h's order).

#include "raster/raster.h"
#include "scene/atlas.h"
#include "scene/scene.h"

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <map>
#include <string>
#include <vector>

namespace scenedump {

using namespace brulion::atrament;

class Writer {
public:
    std::vector<std::uint8_t> bytes;
    template<class T> void raw(const T &v)
    {
        const auto *p = reinterpret_cast<const std::uint8_t *>(&v);
        bytes.insert(bytes.end(), p, p + sizeof(T));
    }
    void u8(std::uint8_t v) { raw(v); }
    void u32(std::uint32_t v) { raw(v); }
    void i32(std::int32_t v) { raw(v); }
    void f32(float v) { raw(v); }
    void rect(const Rect &r)
    {
        f32(r.origin.x);
        f32(r.origin.y);
        f32(r.size.width);
        f32(r.size.height);
    }
    void color(const Color &c)
    {
        f32(c.r);
        f32(c.g);
        f32(c.b);
        f32(c.a);
    }
    void corners(const Corners &c)
    {
        f32(c.topLeft);
        f32(c.topRight);
        f32(c.bottomRight);
        f32(c.bottomLeft);
    }
    void edges(const Edges &e)
    {
        f32(e.top);
        f32(e.right);
        f32(e.bottom);
        f32(e.left);
    }
    void tile(const AtlasTile &t)
    {
        u32(t.page);
        u8(std::uint8_t(t.kind));
        i32(t.x);
        i32(t.y);
        i32(t.width);
        i32(t.height);
    }
};

inline std::vector<std::uint8_t> serialize(const Scene &scene, const Atlas &atlas, int w, int h, Color clear,
                                           std::optional<Rect> damage)
{
    Writer out;
    out.bytes.insert(out.bytes.end(), {'A', 'T', 'S', 'C'});
    out.u32(1);
    out.i32(w);
    out.i32(h);
    out.color(clear);
    out.u8(damage ? 1 : 0);
    out.rect(damage.value_or(Rect{}));
    out.u32(std::uint32_t(atlas.pages().size()));
    for (const AtlasPage &page : atlas.pages()) {
        out.u8(std::uint8_t(page.kind));
        out.i32(page.width);
        out.i32(page.height);
        const int bpp = page.bytesPerPixel();
        // Every page these scenes use was only written to (never cleaned): its dirty rectangle
        // holds all of its bytes that are not zero.
        const int x0 = std::max(0, int(page.dirty.left()));
        const int y0 = std::max(0, int(page.dirty.top()));
        const int x1 = std::min(page.width, int(page.dirty.right()));
        const int y1 = std::min(page.height, int(page.dirty.bottom()));
        const int dw = std::max(0, x1 - x0);
        const int dh = std::max(0, y1 - y0);
        out.i32(x0);
        out.i32(y0);
        out.i32(dw);
        out.i32(dh);
        for (int y = y0; y < y0 + dh; ++y) {
            const std::uint8_t *row = page.pixels.data() + (std::size_t(y) * std::size_t(page.width) + std::size_t(x0)) * std::size_t(bpp);
            out.bytes.insert(out.bytes.end(), row, row + std::size_t(dw) * std::size_t(bpp));
        }
    }
    // Pictures by identity (the same image object is one picture).
    std::map<const ImageData *, std::uint32_t> images;
    std::vector<const ImageData *> order;
    for (const Primitive &p : scene.primitives())
        if (const auto *pic = std::get_if<Picture>(&p); pic && pic->image && !images.count(pic->image.get())) {
            images[pic->image.get()] = std::uint32_t(order.size());
            order.push_back(pic->image.get());
        }
    out.u32(std::uint32_t(order.size()));
    for (const ImageData *image : order) {
        out.i32(image->width);
        out.i32(image->height);
        out.u32(std::uint32_t(image->pixels.size()));
        for (const Pixel &px : image->pixels)
            out.raw(px);
    }
    out.u32(std::uint32_t(scene.size()));
    for (const Primitive &p : scene.primitives()) {
        out.u8(std::uint8_t(p.index()));
        std::visit([&](const auto &prim) {
            using T = std::decay_t<decltype(prim)>;
            out.rect(prim.mask.bounds);
            if constexpr (std::is_same_v<T, Quad>) {
                out.rect(prim.bounds);
                out.u8(std::uint8_t(prim.background.kind));
                out.color(prim.background.color);
                out.color(prim.background.color2);
                out.f32(prim.background.angle);
                out.color(prim.borderColor);
                out.edges(prim.borderWidths);
                out.corners(prim.cornerRadii);
            } else if constexpr (std::is_same_v<T, Shadow>) {
                out.rect(prim.bounds);
                out.corners(prim.cornerRadii);
                out.color(prim.color);
                out.f32(prim.blurRadius);
            } else if constexpr (std::is_same_v<T, MonochromeSprite>) {
                out.rect(prim.bounds);
                out.color(prim.color);
                out.tile(prim.tile);
            } else if constexpr (std::is_same_v<T, ColorSprite>) {
                out.rect(prim.bounds);
                out.tile(prim.tile);
                out.f32(prim.opacity);
                out.u8(prim.grayscale ? 1 : 0);
            } else if constexpr (std::is_same_v<T, Picture>) {
                out.rect(prim.bounds);
                out.corners(prim.cornerRadii);
                out.i32(prim.image ? std::int32_t(images[prim.image.get()]) : -1);
                out.rect(prim.source);
                out.f32(prim.opacity);
                out.u8(prim.grayscale ? 1 : 0);
            } else if constexpr (std::is_same_v<T, PathPrimitive>) {
                out.color(prim.color);
                out.rect(prim.bounds);
                out.u8(std::uint8_t(prim.fillRule));
                out.u32(std::uint32_t(prim.points.size()));
                for (const Point &pt : prim.points) {
                    out.f32(pt.x);
                    out.f32(pt.y);
                }
                out.u32(std::uint32_t(prim.contourEnds.size()));
                for (const std::uint32_t e : prim.contourEnds)
                    out.u32(e);
            } else if constexpr (std::is_same_v<T, Underline>) {
                out.rect(prim.bounds);
                out.color(prim.color);
                out.f32(prim.thickness);
                out.u8(prim.wavy ? 1 : 0);
            }
        }, p);
    }
    return out.bytes;
}

inline bool writeFile(const std::string &path, const std::vector<std::uint8_t> &bytes)
{
    FILE *f = std::fopen(path.c_str(), "wb");
    if (!f)
        return false;
    const bool ok = std::fwrite(bytes.data(), 1, bytes.size(), f) == bytes.size();
    return std::fclose(f) == 0 && ok;
}

} // namespace scenedump
