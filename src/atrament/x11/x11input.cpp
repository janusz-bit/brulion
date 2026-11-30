#include "x11/x11input.h"

#include <linux/input-event-codes.h>

#include <charconv>
#include <iterator>
#include <string_view>

namespace brulion::atrament::x11 {

std::uint32_t evdevButton(std::uint8_t button)
{
    switch (button) {
    case 1: return BTN_LEFT;
    case 2: return BTN_MIDDLE;
    case 3: return BTN_RIGHT;
    case 8: return BTN_SIDE;
    case 9: return BTN_EXTRA;
    default: return 0;
    }
}

std::optional<WheelStep> wheelStep(std::uint8_t button)
{
    constexpr double kLine = 40;
    if (button < 4 || button > 7)
        return std::nullopt;
    const int axis = button < 6 ? 0 : 1;
    return WheelStep{axis, button % 2 == 0 ? -kLine : kLine};
}

std::optional<CursorNames> cursorNames(CursorStyle style)
{
    // In CursorStyle's order.
    static constexpr CursorNames kNames[] = {
            {"default", "left_ptr"},
            {"text", "xterm"},
            {"pointer", "hand2"},
            {"crosshair", "crosshair"},
            {"grab", "openhand"},
            {"grabbing", "closedhand"},
            {"ew-resize", "sb_h_double_arrow"},
            {"ns-resize", "sb_v_double_arrow"},
            {"col-resize", "sb_h_double_arrow"},
            {"row-resize", "sb_v_double_arrow"},
            {"not-allowed", "crossed_circle"},
            {"wait", "watch"},
    };
    static_assert(std::size(kNames) == std::size_t(CursorStyle::None));
    if (style == CursorStyle::None)
        return std::nullopt;
    return kNames[std::size_t(style)];
}

std::uint32_t moveResizeDirection(std::optional<PlatformWindow::ResizeEdge> edge)
{
    // In ResizeEdge's order: Top, Bottom, Left, Right, TopLeft, TopRight, BottomLeft, BottomRight.
    static constexpr std::uint32_t kDirections[] = {1, 5, 7, 3, 0, 2, 6, 4};
    static_assert(std::size(kDirections) == std::size_t(PlatformWindow::ResizeEdge::BottomRight) + 1);
    return edge ? kDirections[std::size_t(*edge)] : 8;
}

float scaleFromResources(std::string_view resources)
{
    constexpr std::string_view key = "Xft.dpi:";
    for (std::size_t at = 0; at < resources.size();) {
        const std::size_t end = std::min(resources.find('\n', at), resources.size());
        std::string_view line = resources.substr(at, end - at);
        at = end + 1;
        if (!line.starts_with(key))
            continue;
        line.remove_prefix(key.size());
        while (!line.empty() && (line.front() == ' ' || line.front() == '\t'))
            line.remove_prefix(1);
        double dpi = 0;
        const auto [ptr, error] = std::from_chars(line.data(), line.data() + line.size(), dpi);
        return error == std::errc() && dpi >= 48 && dpi <= 960 ? float(dpi / 96) : 1.0f;
    }
    return 1;
}

} // namespace brulion::atrament::x11
