#pragma once

// Private to src/atrament/layout: the layout of whole roots kept across frames (docs/ATRAMENT.md
// "M4: a keystroke's frame"). A frame rebuilds every node, but a root whose subtree is the same
// as last frame's — the same styles in the same shape, the same measured leaves — laid out in the
// same available space has the same rects: the memo gives them back instead of the flex
// algorithm.
//
// "The same" is a fingerprint of 128 bits (two hashes with independent seeds) over every field of
// every style, the children's fingerprints in order, and each measured leaf's key: what the leaf
// says its measure depends on (a text's runs and paragraph style, its fonts' generation). A
// measured leaf without a key makes its root's fingerprint unusable: such a root is laid out
// every time. Entries live while used: one a frame did not ask for is dropped at the next
// frame's clear().

#include "layout/layout.h"

#include <cstddef>
#include <cstdint>
#include <unordered_map>
#include <vector>

namespace brulion::atrament::layout_detail {

struct Fingerprint {
    std::uint64_t a = 0;
    std::uint64_t b = 0;
    bool keyed = true; // false: a measured leaf below has no key

    // A style's every field (a new LayoutStyle field must come here: memo.cpp checks its size).
    static Fingerprint ofStyle(const LayoutStyle &style);
    void add(std::uint64_t v);
    void add(float v);
    void add(const Fingerprint &child);
    bool operator==(const Fingerprint &) const = default;
};

class LayoutMemo {
public:
    // The rects of the subtree laid out for this fingerprint in this space (in the engine's walk
    // order), or nullptr.
    const std::vector<NodeLayout> *find(const Fingerprint &print, AvailableSpace width, AvailableSpace height);
    void store(const Fingerprint &print, AvailableSpace width, AvailableSpace height,
               std::vector<NodeLayout> layouts);
    // A frame ended: what it did not use goes.
    void endFrame();

    std::size_t hits() const { return m_hits; }
    std::size_t misses() const { return m_misses; }
    std::size_t size() const { return m_entries.size(); }

private:
    struct Entry {
        Fingerprint print;
        AvailableSpace width;
        AvailableSpace height;
        std::vector<NodeLayout> layouts;
        bool used = true;
    };
    static std::uint64_t keyOf(const Fingerprint &print, AvailableSpace width, AvailableSpace height);

    std::unordered_map<std::uint64_t, Entry> m_entries;
    std::size_t m_hits = 0;
    std::size_t m_misses = 0;
};

} // namespace brulion::atrament::layout_detail
