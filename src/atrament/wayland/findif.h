#pragma once
// The protocol's objects are kept in small vectors (windows, outputs, offers) and found by the
// proxy an event names: the element that matches, or null.
#include <algorithm>

namespace brulion::atrament::wayland {

template<class Container, class Predicate>
auto *findIf(Container &items, Predicate matches)
{
    const auto it = std::find_if(items.begin(), items.end(), matches);
    return it != items.end() ? &*it : nullptr;
}

} // namespace brulion::atrament::wayland
