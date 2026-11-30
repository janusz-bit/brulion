#include "android/androidinput.h"

#include <cmath>
#include <string>

namespace brulion::atrament::droid {

namespace {

struct KeyName {
    int code;
    const char16_t *name;
};
// android.view.KeyEvent's key codes with names of their own.
constexpr KeyName kKeyNames[] = {
        {66, u"enter"},   {160, u"enter"}, {111, u"escape"}, {61, u"tab"},    {67, u"backspace"}, {112, u"delete"},
        {124, u"insert"}, {122, u"home"},  {123, u"end"},    {92, u"pageup"}, {93, u"pagedown"},  {21, u"left"},
        {22, u"right"},   {19, u"up"},     {20, u"down"},    {62, u"space"},  {82, u"menu"},      {4, u"back"},
};
constexpr int kKeyA = 29, kKeyZ = 54, kKeyF1 = 131, kKeyF12 = 142;

std::u16string utf16(char32_t c)
{
    if (c < 0x10000)
        return std::u16string(1, char16_t(c));
    const char32_t v = c - 0x10000;
    return {char16_t(0xD800 + (v >> 10)), char16_t(0xDC00 + (v & 0x3FF))};
}

bool printable(char32_t c)
{
    return c >= 0x20 && c != 0x7F && !(c >= 0x80 && c < 0xA0) && c < 0x110000;
}

PointerKind kindOf(int toolType)
{
    switch (toolType) {
    case motion::ToolStylus:
    case motion::ToolEraser: return PointerKind::Pen;
    case motion::ToolMouse: return PointerKind::Mouse;
    default: return PointerKind::Touch;
    }
}

MouseButton buttonOf(int buttonState)
{
    if (buttonState & motion::ButtonSecondary)
        return MouseButton::Right;
    if (buttonState & motion::ButtonTertiary)
        return MouseButton::Middle;
    if (buttonState & motion::ButtonBack)
        return MouseButton::Back;
    if (buttonState & motion::ButtonForward)
        return MouseButton::Forward;
    return MouseButton::Left;
}

} // namespace

Modifiers modifiersFromMeta(int metaState)
{
    Modifiers m;
    m.shift = metaState & meta::Shift;
    m.alt = metaState & meta::Alt;
    m.control = metaState & meta::Ctrl;
    m.platform = metaState & meta::Meta;
    m.function = metaState & meta::Function;
    return m;
}

Keystroke keystrokeFromKeyCode(int keyCode, int metaState, char32_t baseChar, char32_t typedChar)
{
    Keystroke k;
    k.modifiers = modifiersFromMeta(metaState);
    for (const KeyName &n : kKeyNames) {
        if (n.code == keyCode) {
            k.key = n.name;
            break;
        }
    }
    if (k.key.empty() && keyCode >= kKeyA && keyCode <= kKeyZ)
        k.key = std::u16string(1, char16_t(u'a' + (keyCode - kKeyA)));
    if (k.key.empty() && keyCode >= kKeyF1 && keyCode <= kKeyF12)
        for (const char c : "f" + std::to_string(keyCode - kKeyF1 + 1))
            k.key += char16_t(c);
    if (k.key.empty() && printable(baseChar))
        k.key = utf16(baseChar >= U'A' && baseChar <= U'Z' ? baseChar - U'A' + U'a' : baseChar);
    // Text that the key types: never control characters, never with Ctrl or Meta.
    if (printable(typedChar) && !k.modifiers.control && !k.modifiers.platform)
        k.keyChar = utf16(typedChar);
    return k;
}

int MotionRouter::countClick(Point p, EventTime time)
{
    const bool near = m_lastTap && time - *m_lastTap <= doubleTapInterval
                      && std::hypot(p.x - m_lastTapAt.x, p.y - m_lastTapAt.y) <= doubleTapSlop;
    m_tapCount = near ? m_tapCount + 1 : 1;
    m_lastTap = time;
    m_lastTapAt = p;
    return m_tapCount;
}

std::vector<PlatformInput> MotionRouter::press(const Motion &m, PointerKind kind)
{
    m_kind = kind;
    m_pressed = kind == PointerKind::Mouse ? buttonOf(m.buttonState) : MouseButton::Left;
    m_clickCount = countClick(m.position, m.time);
    return {MouseDownEvent{*m_pressed, m.position, modifiersFromMeta(m.metaState), m_clickCount, kind, m.time}};
}

std::vector<PlatformInput> MotionRouter::release(const Motion &m, bool cancelled)
{
    MouseUpEvent up{*m_pressed, m.position, modifiersFromMeta(m.metaState), m_clickCount, m_kind, m.time, cancelled};
    m_pressed.reset();
    if (cancelled) {
        m_tapCount = 0;
        m_lastTap.reset();
    }
    return {up};
}

std::vector<PlatformInput> MotionRouter::route(const Motion &m)
{
    switch (m.action) {
    case motion::Down:
        m_ignoring = false;
        if (m_pressed)
            return {};
        return press(m, kindOf(m.toolType));
    case motion::PointerDown:
        if (!m_pressed || m_ignoring)
            return {};
        m_ignoring = true;
        return release(m, true);
    case motion::Move:
        if (m_ignoring || !m_pressed)
            return {};
        return {MouseMoveEvent{m.position, m_pressed, modifiersFromMeta(m.metaState), m_kind, m.time}};
    case motion::Up:
        if (m_ignoring || !m_pressed) {
            m_ignoring = false;
            return {};
        }
        return release(m, false);
    case motion::Cancel:
        m_ignoring = false;
        if (!m_pressed)
            return {};
        return release(m, true);
    case motion::HoverEnter:
    case motion::HoverMove:
        return {MouseMoveEvent{m.position, std::nullopt, modifiersFromMeta(m.metaState), kindOf(m.toolType), m.time}};
    case motion::HoverExit: return {MouseExitEvent{m.position, modifiersFromMeta(m.metaState)}};
    case motion::Scroll:
        return {ScrollWheelEvent{m.position,
                                 {m.scroll.x * kWheelLine, -m.scroll.y * kWheelLine},
                                 false,
                                 TouchPhase::Moved,
                                 modifiersFromMeta(m.metaState)}};
    default: return {};
    }
}

} // namespace brulion::atrament::droid
