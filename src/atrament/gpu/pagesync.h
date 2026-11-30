#pragma once

// What a GPU renderer copies of an atlas's pages (the WebGPU and WebGL2 renderers' shared part;
// the QRhi renderer's syncAtlas is the same rule): a page's texture is copied whole when it is new,
// changed size or kind, or another renderer cleaned the page since this one's copy; else only its
// dirty rectangle, which holds every change since the page was last cleaned.

#include "gpu/gpuframe.h"
#include "scene/atlas.h"

#include <algorithm>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <unordered_map>
#include <vector>

namespace brulion::atrament::pagesync {

// A renderer's copy of one page: what it was copied from. A renderer's mirror derives from it.
struct PageCopy {
    bool copied = false;
    std::uint64_t revision = 0;
    int width = 0;
    int height = 0;
    AtlasKind kind = AtlasKind::Alpha;

    bool upToDate(const AtlasPage &page) const
    {
        return copied && revision == page.revision && width == page.width && height == page.height;
    }
    bool needsWhole(const AtlasPage &page) const
    {
        return !copied || width != page.width || height != page.height || kind != page.kind
               || revision < page.cleanRevision;
    }
};

// The page has its pixels (a page may be listed before its pixels are allocated).
inline bool complete(const AtlasPage &page)
{
    return page.width > 0 && page.height > 0
           && page.pixels.size()
                      >= std::size_t(page.width) * std::size_t(page.height) * std::size_t(page.bytesPerPixel());
}

// The page's dirty rectangle in whole texels inside it; nullopt: nothing to copy.
struct TexelRect {
    int x = 0;
    int y = 0;
    int width = 0;
    int height = 0;
    // The rectangle's first byte in the page's pixels (rows of the page's width).
    std::size_t start(const AtlasPage &page) const
    {
        return (std::size_t(y) * std::size_t(page.width) + std::size_t(x)) * std::size_t(page.bytesPerPixel());
    }
};
inline std::optional<TexelRect> dirtyRect(const AtlasPage &page)
{
    if (!complete(page))
        return std::nullopt;
    const auto clampTo = [](float v, int hi) { return std::clamp(int(std::floor(v)), 0, hi); };
    TexelRect r;
    r.x = clampTo(page.dirty.left(), page.width);
    r.y = clampTo(page.dirty.top(), page.height);
    r.width = std::clamp(int(std::ceil(page.dirty.right())), r.x, page.width) - r.x;
    r.height = std::clamp(int(std::ceil(page.dirty.bottom())), r.y, page.height) - r.y;
    if (r.width <= 0 || r.height <= 0)
        return std::nullopt;
    return r;
}

// Brings `mirrors` up to `atlas`: `whole(mirror, page)` or `dirty(mirror, page)` per changed page
// (each returns the bytes it uploaded), then marks the page clean. Returns the bytes uploaded.
template<typename Mirror, typename Whole, typename Dirty>
std::size_t sync(std::vector<Mirror> &mirrors, Atlas &atlas, Whole &&whole, Dirty &&dirty)
{
    const std::vector<AtlasPage> &pages = atlas.pages();
    if (mirrors.size() < pages.size())
        mirrors.resize(pages.size());
    std::size_t uploaded = 0;
    for (std::uint32_t i = 0; i < pages.size(); ++i) {
        const AtlasPage &page = pages[i];
        Mirror &m = mirrors[i];
        if (m.upToDate(page))
            continue;
        uploaded += m.needsWhole(page) ? whole(m, page) : dirty(m, page);
        m.copied = true;
        m.revision = page.revision;
        m.width = page.width;
        m.height = page.height;
        m.kind = page.kind;
        atlas.markClean(i);
    }
    return uploaded;
}

// Pictures not drawn for this many frames lose their textures.
inline constexpr std::uint64_t kPictureIdleFrames = 120;

// A renderer's copy of one picture (ImageData, by its id). A renderer's mirror derives from it.
struct PictureCopy {
    std::uint64_t lastUsed = 0;
    bool made = false;
};

// The frame's pictures given textures (`make(mirror, image)`, once per picture: returns the bytes
// uploaded), marked used in frame `frameNumber`; those idle for kPictureIdleFrames dropped.
template<typename Mirror, typename Make>
std::size_t syncPictures(std::unordered_map<std::uint64_t, Mirror> &pictures, const GpuFrame &frame,
                         std::uint64_t frameNumber, Make &&make)
{
    std::size_t uploaded = 0;
    for (const std::shared_ptr<const ImageData> &image : frame.pictures) {
        Mirror &m = pictures[image->id];
        m.lastUsed = frameNumber;
        if (m.made || image->width <= 0 || image->height <= 0)
            continue;
        m.made = true;
        uploaded += make(m, *image);
    }
    std::erase_if(pictures, [frameNumber](const auto &entry) {
        return frameNumber - entry.second.lastUsed > kPictureIdleFrames;
    });
    return uploaded;
}

// A renderer's state before drawing `frame` (the next frame number; both atlases' pages; the frame's
// pictures). `State` has `frameNumber`, `pages` (the atlas's mirrors, the path atlas's),
// `pictures`, and uploadWhole, uploadDirty and makePicture. Returns the bytes uploaded.
template<typename State>
std::size_t syncFrame(State &s, const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas)
{
    ++s.frameNumber;
    const auto whole = [&s](auto &m, const AtlasPage &page) { return s.uploadWhole(m, page); };
    const auto dirty = [&s](auto &m, const AtlasPage &page) { return s.uploadDirty(m, page); };
    return sync(s.pages[0], atlas, whole, dirty) + sync(s.pages[1], pathAtlas, whole, dirty)
           + syncPictures(s.pictures, frame, s.frameNumber,
                          [&s](auto &m, const ImageData &image) { return s.makePicture(m, image); });
}

// The textures a renderer's state mirrors: atlas pages copied, pictures kept.
template<typename State>
std::size_t texturesMirrored(const State &s)
{
    std::size_t count = s.pictures.size();
    for (const auto &mirrors : s.pages)
        for (const auto &m : mirrors)
            count += m.copied ? 1 : 0;
    return count;
}

// A renderer's render(): nothing when its state is not valid; else the frame's textures synced,
// `draw(stats)` (the instances uploaded, the batches drawn), the textures counted.
template<typename State, typename Stats, typename Draw>
void renderFrame(State &s, Stats &stats, const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, Draw &&draw)
{
    stats = {};
    if (!s.valid)
        return;
    stats.uploadedBytes = syncFrame(s, frame, atlas, pathAtlas);
    draw(stats);
    stats.textures = texturesMirrored(s);
}

} // namespace brulion::atrament::pagesync
