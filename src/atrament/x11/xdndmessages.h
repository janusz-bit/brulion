#pragma once
// XDND's client messages (docs/ATRAMENT.md "M4: X11", drag and drop; freedesktop.org's XDND
// protocol, version 5): their five 32-bit words read and written. Pure: the platform sends them
// and interns the atoms.
#include <array>
#include <cstdint>
#include <optional>
#include <vector>

namespace brulion::atrament::x11 {

using XdndWords = std::array<std::uint32_t, 5>;
inline constexpr std::uint32_t kXdndVersion = 5;

// XdndEnter: the source's window, its version, up to three types (more: in its XdndTypeList).
struct XdndEnter {
    std::uint32_t source = 0;
    std::uint32_t version = 0;
    bool moreTypes = false;
    std::vector<std::uint32_t> types; // (the first three; none of them 0)
};
XdndWords enterWords(const XdndEnter &enter);
XdndEnter enterOf(const XdndWords &w);

// XdndPosition: the pointer on the root window, the event's time, the action the source asks for.
struct XdndPosition {
    std::uint32_t source = 0;
    std::int16_t rootX = 0;
    std::int16_t rootY = 0;
    std::uint32_t time = 0;
    std::uint32_t action = 0;
};
XdndWords positionWords(const XdndPosition &position);
XdndPosition positionOf(const XdndWords &w);

// XdndStatus: the target's answer — whether it would take a drop here and with which action
// (positions always wanted: no rectangle to stay quiet in).
struct XdndStatus {
    std::uint32_t target = 0;
    bool accepts = false;
    std::uint32_t action = 0;
};
XdndWords statusWords(const XdndStatus &status);
XdndStatus statusOf(const XdndWords &w);

// XdndDrop (the source, the time) and XdndLeave (the source); XdndFinished (the target, whether it
// took the drop, the action it performed: none unless it took it).
XdndWords dropWords(std::uint32_t source, std::uint32_t time);
XdndWords leaveWords(std::uint32_t source);
struct XdndFinished {
    std::uint32_t target = 0;
    bool taken = false;
    std::uint32_t action = 0;
};
XdndWords finishedWords(const XdndFinished &finished);
XdndFinished finishedOf(const XdndWords &w);

} // namespace brulion::atrament::x11
