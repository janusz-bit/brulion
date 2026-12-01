#include "layout/memo.h"

#include "base/hash.h"

#include <utility>

namespace brulion::atrament::layout_detail {

namespace {

// The second hash's own seed: the two never mix the same way.
constexpr std::uint64_t kSecondSeed = 0x6c61796f75746d6dull; // "layoutmm"

// Every field of LayoutStyle is hashed below; a new one changes its size and stops the build here
// until it is added.
static_assert(sizeof(LayoutStyle) == 188, "a new LayoutStyle field: add it to Fingerprint::ofStyle");

std::uint64_t pair(float x, float y)
{
    return std::uint64_t(floatBits(x)) << 32 | floatBits(y);
}

std::uint64_t lengthWord(Length l)
{
    return std::uint64_t(l.unit) << 32 | floatBits(l.value);
}

} // namespace

// Words, not hashCombine per value: a frame fingerprints every node, so a style costs a few dozen
// multiplies (the two lanes are different mixes with different seeds; LayoutMemo::keyOf finishes
// with hashCombine).
Fingerprint Fingerprint::ofStyle(const LayoutStyle &s)
{
    Fingerprint f;
    f.a = kHashSeed;
    f.b = kSecondSeed;
    f.add((std::uint64_t(s.display) << 56) | (std::uint64_t(s.position) << 48) | (std::uint64_t(s.flexDirection) << 40)
          | (std::uint64_t(s.flexWrap) << 32) | (std::uint64_t(s.justifyContent) << 24)
          | (std::uint64_t(s.alignItems) << 16) | (std::uint64_t(s.alignSelf) << 8) | std::uint64_t(s.alignContent));
    f.add(std::uint64_t(s.overflowX) << 40 | std::uint64_t(s.overflowY) << 32
          | std::uint64_t(s.aspectRatio.has_value()));
    f.add(pair(s.flexGrow, s.flexShrink));
    f.add(pair(s.aspectRatio.value_or(0.0f), s.rowGap));
    f.add(pair(s.columnGap, 0));
    for (const Length l : {s.flexBasis, s.width, s.height, s.minWidth, s.minHeight, s.maxWidth, s.maxHeight})
        f.add(lengthWord(l));
    for (const LengthEdges &e : {s.margin, s.inset})
        for (const Length l : {e.top, e.right, e.bottom, e.left})
            f.add(lengthWord(l));
    for (const Edges &e : {s.padding, s.border}) {
        f.add(pair(e.top, e.right));
        f.add(pair(e.bottom, e.left));
    }
    return f;
}

void Fingerprint::add(std::uint64_t v)
{
    a = (a ^ v) * 0x9e3779b97f4a7c15ull;
    a ^= a >> 32;
    b = (b + v) * 0xc2b2ae3d27d4eb4full;
    b ^= b >> 29;
}

void Fingerprint::add(float v)
{
    add(std::uint64_t(floatBits(v)));
}

void Fingerprint::add(const Fingerprint &child)
{
    add(child.a);
    add(child.b);
    keyed = keyed && child.keyed;
}

std::uint64_t LayoutMemo::keyOf(const Fingerprint &print, AvailableSpace width, AvailableSpace height)
{
    std::uint64_t h = hashCombine(print.a, std::uint64_t(width.kind) << 8 | std::uint64_t(height.kind));
    h = hashFloat(width.value, h);
    return hashFloat(height.value, h);
}

const std::vector<NodeLayout> *LayoutMemo::find(const Fingerprint &print, AvailableSpace width,
                                                AvailableSpace height)
{
    const auto it = m_entries.find(keyOf(print, width, height));
    if (it == m_entries.end() || !(it->second.print == print) || !(it->second.width == width)
        || !(it->second.height == height)) {
        ++m_misses;
        return nullptr;
    }
    ++m_hits;
    it->second.used = true;
    return &it->second.layouts;
}

void LayoutMemo::store(const Fingerprint &print, AvailableSpace width, AvailableSpace height,
                       std::vector<NodeLayout> layouts)
{
    m_entries[keyOf(print, width, height)] = Entry{print, width, height, std::move(layouts), true};
}

void LayoutMemo::endFrame()
{
    std::erase_if(m_entries, [](const auto &e) { return !e.second.used; });
    for (auto &[key, entry] : m_entries)
        entry.used = false;
}

} // namespace brulion::atrament::layout_detail
