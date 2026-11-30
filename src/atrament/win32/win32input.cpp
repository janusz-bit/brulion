#include "win32/win32input.h"

#include <windows.h>

// (After windows.h, which it needs: the composition's clause attributes.)
#include <imm.h>

#include <algorithm>
#include <cmath>
#include <string>

namespace brulion::atrament::win32 {

namespace {

struct KeyName {
    std::uint32_t vk;
    const char16_t *name;
};
constexpr KeyName kKeyNames[] = {
        {VK_RETURN, u"enter"},  {VK_ESCAPE, u"escape"}, {VK_TAB, u"tab"},     {VK_BACK, u"backspace"},
        {VK_DELETE, u"delete"}, {VK_INSERT, u"insert"}, {VK_HOME, u"home"},   {VK_END, u"end"},
        {VK_PRIOR, u"pageup"},  {VK_NEXT, u"pagedown"}, {VK_LEFT, u"left"},   {VK_RIGHT, u"right"},
        {VK_UP, u"up"},         {VK_DOWN, u"down"},     {VK_SPACE, u"space"}, {VK_APPS, u"menu"},
};

bool printable(std::u16string_view text)
{
    return !text.empty() && std::none_of(text.begin(), text.end(), [](char16_t c) { return c < 0x20 || c == 0x7f; });
}

std::u16string nameOf(const KeyPress &key, bool altGr)
{
    const auto named = std::find_if(std::begin(kKeyNames), std::end(kKeyNames),
                                    [&key](const KeyName &n) { return n.vk == key.vk; });
    if (named != std::end(kKeyNames))
        return named->name;
    if (key.vk >= VK_F1 && key.vk <= VK_F24) {
        std::u16string name = u"f";
        for (const char c : std::to_string(key.vk - VK_F1 + 1))
            name += char16_t(c);
        return name;
    }
    // A character sent as itself (VK_PACKET) or AltGr's: named by what it types.
    if (key.vk == VK_PACKET || altGr)
        return key.lowerText;
    if (key.base >= 0x20)
        return std::u16string(1, key.base);
    return {};
}

} // namespace

Keystroke keystrokeOf(const KeyPress &key)
{
    Keystroke k;
    k.modifiers = key.modifiers;
    const bool altGr = key.modifiers.control && key.modifiers.alt && printable(key.text);
    if (altGr) {
        k.modifiers.control = false;
        k.modifiers.alt = false;
    }
    k.key = nameOf(key, altGr);
    // Text that the key types: never control characters, never with Ctrl, Alt or the Windows key.
    if (printable(key.text) && !k.modifiers.control && !k.modifiers.alt && !k.modifiers.platform)
        k.keyChar = key.text;
    return k;
}

Modifiers modifiersOf(const std::function<bool(std::uint32_t vk)> &down)
{
    Modifiers m;
    m.control = down(VK_CONTROL);
    m.alt = down(VK_MENU);
    m.shift = down(VK_SHIFT);
    m.platform = down(VK_LWIN) || down(VK_RWIN);
    return m;
}

std::optional<ButtonMessage> buttonOf(std::uint32_t message, std::uint32_t xbutton)
{
    switch (message) {
    case WM_LBUTTONDOWN: return ButtonMessage{MouseButton::Left, true};
    case WM_LBUTTONUP: return ButtonMessage{MouseButton::Left, false};
    case WM_RBUTTONDOWN: return ButtonMessage{MouseButton::Right, true};
    case WM_RBUTTONUP: return ButtonMessage{MouseButton::Right, false};
    case WM_MBUTTONDOWN: return ButtonMessage{MouseButton::Middle, true};
    case WM_MBUTTONUP: return ButtonMessage{MouseButton::Middle, false};
    case WM_XBUTTONDOWN:
    case WM_XBUTTONUP:
        if (xbutton != XBUTTON1 && xbutton != XBUTTON2)
            return std::nullopt;
        return ButtonMessage{xbutton == XBUTTON1 ? MouseButton::Back : MouseButton::Forward, message == WM_XBUTTONDOWN};
    default: return std::nullopt;
    }
}

Point wheelDelta(int delta, bool horizontal, std::uint32_t lines, float page)
{
    const float notches = float(delta) / WHEEL_DELTA;
    const float perNotch = lines == WHEEL_PAGESCROLL ? page : float(lines) * 40;
    // (Turned away from the user, Windows' delta is positive: towards the start.)
    return horizontal ? Point{notches * perNotch, 0} : Point{0, -notches * perNotch};
}

int ClickCounter::press(Point p, MouseButton button, std::chrono::steady_clock::time_point now,
                        std::chrono::milliseconds interval, Size slop)
{
    const bool nearby =
            std::abs(p.x - lastPosition.x) <= slop.width / 2 && std::abs(p.y - lastPosition.y) <= slop.height / 2;
    count = lastButton == button && now - last <= interval && nearby ? count + 1 : 1;
    last = now;
    lastPosition = p;
    lastButton = button;
    return count;
}

void copyToDib(const RasterTarget &frame, std::uint32_t *dib, int strideBytes)
{
    const int stride = strideBytes / 4;
    for (int y = 0; y < frame.height; ++y) {
        std::uint32_t *row = dib + std::size_t(y) * std::size_t(stride);
        for (int x = 0; x < frame.width; ++x) {
            const Pixel p = frame.at(x, y);
            row[x] = std::uint32_t(p.a) << 24 | std::uint32_t(p.r) << 16 | std::uint32_t(p.g) << 8 | p.b;
        }
    }
}

void applyComposition(InputHandler &handler, const ImeComposition &composition)
{
    if (composition.result)
        handler.replaceText(std::nullopt, *composition.result);
    if (!composition.composing)
        return;
    const std::u16string &text = *composition.composing;
    if (text.empty()) {
        // (Nothing composed any more: the marked text goes, nothing is left marked.)
        if (handler.markedRange())
            handler.replaceText(std::nullopt, u"");
        return;
    }
    const int length = int(text.size());
    if (const std::optional<Range> target = composition.target) {
        const int start = std::clamp(target->start, 0, length);
        handler.replaceAndMarkText(std::nullopt, text, Range{start, std::clamp(target->end, start, length)});
        return;
    }
    const int caret = composition.cursor < 0 ? length : std::min(composition.cursor, length);
    handler.replaceAndMarkText(std::nullopt, text, Range{caret, caret});
}

std::optional<Range> targetClause(std::span<const std::uint8_t> attributes)
{
    const auto isTarget = [](std::uint8_t a) { return a == ATTR_TARGET_CONVERTED || a == ATTR_TARGET_NOTCONVERTED; };
    const auto first = std::find_if(attributes.begin(), attributes.end(), isTarget);
    if (first == attributes.end())
        return std::nullopt;
    const auto end = std::find_if_not(first, attributes.end(), isTarget);
    return Range{int(first - attributes.begin()), int(end - attributes.begin())};
}

void endComposition(InputHandler &handler)
{
    if (handler.markedRange())
        handler.replaceText(std::nullopt, u"");
}

std::optional<Rect> candidateRect(InputHandler &handler, float scale)
{
    int at = 0;
    if (const auto marked = handler.markedRange())
        at = marked->start;
    else if (const auto selection = handler.selection())
        at = selection->focus;
    else
        return std::nullopt;
    const auto bounds = handler.boundsForRange(Range{at, at});
    if (!bounds)
        return std::nullopt;
    return Rect::fromXYWH(bounds->origin.x * scale, bounds->origin.y * scale,
                          std::max(1.0f, bounds->size.width * scale), bounds->size.height * scale);
}

namespace {

std::uint32_t idOf(LPCWSTR resource)
{
    return std::uint32_t(reinterpret_cast<std::uintptr_t>(resource));
}

} // namespace

std::uint32_t cursorIdOf(CursorStyle style)
{
    // (Windows has no hands that grab: the hand that points, and the four arrows that move.)
    switch (style) {
    case CursorStyle::Arrow: return idOf(IDC_ARROW);
    case CursorStyle::IBeam: return idOf(IDC_IBEAM);
    case CursorStyle::PointingHand: return idOf(IDC_HAND);
    case CursorStyle::Crosshair: return idOf(IDC_CROSS);
    case CursorStyle::OpenHand: return idOf(IDC_HAND);
    case CursorStyle::ClosedHand: return idOf(IDC_SIZEALL);
    case CursorStyle::ResizeLeftRight:
    case CursorStyle::ResizeColumn: return idOf(IDC_SIZEWE);
    case CursorStyle::ResizeUpDown:
    case CursorStyle::ResizeRow: return idOf(IDC_SIZENS);
    case CursorStyle::NotAllowed: return idOf(IDC_NO);
    case CursorStyle::Wait: return idOf(IDC_WAIT);
    case CursorStyle::None: return 0;
    }
    return idOf(IDC_ARROW);
}

std::optional<PointerKind> pointerKindOf(std::uint32_t pointerType)
{
    switch (pointerType) {
    case PT_TOUCH: return PointerKind::Touch;
    case PT_PEN: return PointerKind::Pen;
    default: return std::nullopt;
    }
}

bool madeFromTouchOrPen(std::uintptr_t extraInfo)
{
    // (MI_WP_SIGNATURE under MI_WP_SIGNATURE_MASK, as Windows' documentation checks it.)
    return (extraInfo & 0xFFFFFF00u) == 0xFF515700u;
}

Appearance appearanceFrom(std::optional<std::uint32_t> appsUseLightTheme, std::uint32_t highContrastFlags,
                          bool clientAreaAnimation, std::optional<std::uint32_t> textScaleFactor)
{
    Appearance a;
    a.highContrast = (highContrastFlags & HCF_HIGHCONTRASTON) != 0;
    a.dark = !a.highContrast && appsUseLightTheme == 0u;
    a.reducedMotion = !clientAreaAnimation;
    a.textScale = float(std::clamp(textScaleFactor.value_or(100u), 100u, 225u)) / 100;
    return a;
}

Point logicalPoint(int x, int y, float scale)
{
    return {float(x) / scale, float(y) / scale};
}

} // namespace brulion::atrament::win32
