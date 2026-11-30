#pragma once

// What changed between two versions of a text: the range of `before` that `after` replaced (a
// common prefix and suffix around it, never overlapping) and its new text — for a platform that
// learns of an edit as a whole new text (an accessibility client's, a hidden textarea's).

#include <cstddef>
#include <string_view>

namespace brulion::atrament {

struct TextDifference {
    std::size_t from = 0; // in `before`
    std::size_t to = 0;   // in `before`, from <= to
    std::u16string_view inserted; // a view into `after`
    bool isEmpty() const { return from == to && inserted.empty(); }
};

inline TextDifference textDifference(std::u16string_view before, std::u16string_view after)
{
    std::size_t prefix = 0;
    while (prefix < before.size() && prefix < after.size() && before[prefix] == after[prefix])
        ++prefix;
    std::size_t suffix = 0;
    while (suffix < before.size() - prefix && suffix < after.size() - prefix
           && before[before.size() - 1 - suffix] == after[after.size() - 1 - suffix])
        ++suffix;
    return {prefix, before.size() - suffix, after.substr(prefix, after.size() - suffix - prefix)};
}

} // namespace brulion::atrament
