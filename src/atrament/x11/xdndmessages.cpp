#include "x11/xdndmessages.h"

#include <algorithm>
#include <utility>

namespace brulion::atrament::x11 {

namespace {

// A message's flag (the first bit of its second word) and the action in word `slot` (none when the
// flag is off).
std::pair<bool, std::uint32_t> flaggedAction(const XdndWords &w, std::size_t slot)
{
    const bool on = (w[1] & 1) != 0;
    return {on, on ? w[slot] : 0u};
}

} // namespace

XdndWords enterWords(const XdndEnter &enter)
{
    XdndWords w{enter.source, (enter.version << 24) | (enter.moreTypes ? 1u : 0u), 0, 0, 0};
    std::copy_n(enter.types.begin(), std::min<std::size_t>(enter.types.size(), 3), w.begin() + 2);
    return w;
}

XdndEnter enterOf(const XdndWords &w)
{
    XdndEnter e{w[0], w[1] >> 24, (w[1] & 1) != 0, {}};
    std::copy_if(w.begin() + 2, w.end(), std::back_inserter(e.types), [](std::uint32_t t) { return t != 0; });
    return e;
}

XdndWords positionWords(const XdndPosition &p)
{
    return {p.source, 0, (std::uint32_t(std::uint16_t(p.rootX)) << 16) | std::uint16_t(p.rootY), p.time, p.action};
}

XdndPosition positionOf(const XdndWords &w)
{
    return {w[0], std::int16_t(std::uint16_t(w[2] >> 16)), std::int16_t(std::uint16_t(w[2] & 0xffff)), w[3], w[4]};
}

XdndWords statusWords(const XdndStatus &s)
{
    return {s.target, (s.accepts ? 1u : 0u) | 2u, 0, 0, s.accepts ? s.action : 0u};
}

XdndStatus statusOf(const XdndWords &w)
{
    const auto [accepts, action] = flaggedAction(w, 4);
    return {w[0], accepts, action};
}

XdndWords dropWords(std::uint32_t source, std::uint32_t time)
{
    return {source, 0, time, 0, 0};
}

XdndWords leaveWords(std::uint32_t source)
{
    return {source, 0, 0, 0, 0};
}

XdndWords finishedWords(const XdndFinished &f)
{
    return {f.target, f.taken ? 1u : 0u, f.taken ? f.action : 0u, 0, 0};
}

XdndFinished finishedOf(const XdndWords &w)
{
    const auto [taken, action] = flaggedAction(w, 2);
    return {w[0], taken, action};
}

} // namespace brulion::atrament::x11
