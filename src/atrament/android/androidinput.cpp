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

namespace {

// A letter's or a function key's name; empty for other keys.
std::u16string letterOrFunctionKey(int keyCode)
{
    if (keyCode >= kKeyA && keyCode <= kKeyZ)
        return std::u16string(1, char16_t(u'a' + (keyCode - kKeyA)));
    std::u16string name;
    if (keyCode >= kKeyF1 && keyCode <= kKeyF12)
        for (const char c : "f" + std::to_string(keyCode - kKeyF1 + 1))
            name += char16_t(c);
    return name;
}

// The key's name: its own (enter, left…), a letter's or a function key's, else its character.
std::u16string keyName(int keyCode, char32_t baseChar)
{
    for (const KeyName &n : kKeyNames)
        if (n.code == keyCode)
            return n.name;
    if (std::u16string name = letterOrFunctionKey(keyCode); !name.empty())
        return name;
    if (!printable(baseChar))
        return {};
    return utf16(baseChar >= U'A' && baseChar <= U'Z' ? baseChar - U'A' + U'a' : baseChar);
}

} // namespace

Keystroke keystrokeFromKeyCode(int keyCode, int metaState, char32_t baseChar, char32_t typedChar)
{
    Keystroke k;
    k.modifiers = modifiersFromMeta(metaState);
    k.key = keyName(keyCode, baseChar);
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
    if (cancelled)
        m_tapCount = 0; // (the next tap counts from one)
    return {up};
}

std::vector<PlatformInput> MotionRouter::route(const Motion &m)
{
    switch (m.action) {
    case motion::Down:
    case motion::PointerDown:
    case motion::PointerUp:
    case motion::Move:
    case motion::Up:
    case motion::Cancel: return pressed(m);
    default: return hovering(m);
    }
}

// The press followed: down, a second finger, moves, up, cancelled.
std::vector<PlatformInput> MotionRouter::pressed(const Motion &m)
{
    const bool followed = m_pressed && !m_ignoring;
    switch (m.action) {
    case motion::Down:
        m_ignoring = false;
        return m_pressed ? std::vector<PlatformInput>{} : press(m, kindOf(m.toolType));
    case motion::Move: return moved(m, followed);
    case motion::PointerDown: return followed ? secondDown(m) : std::vector<PlatformInput>{};
    case motion::PointerUp:
        if (!m_pinching)
            return {};
        m_pinching = false;
        return pinch(m, TouchPhase::Ended);
    default: // Up, Cancel
        return lifted(m, followed);
    }
}

// The fingers moved: the pinch's step while two are down, else the press's move.
std::vector<PlatformInput> MotionRouter::moved(const Motion &m, bool followed)
{
    if (m_pinching && m.pointerCount >= 2)
        return pinch(m, TouchPhase::Moved);
    if (!followed)
        return {};
    return {MouseMoveEvent{m.position, m_pressed, modifiersFromMeta(m.metaState), m_kind, m.time}};
}

// A second finger: the first's press cancelled; two fingers' pinch starts.
std::vector<PlatformInput> MotionRouter::secondDown(const Motion &m)
{
    m_ignoring = true;
    std::vector<PlatformInput> out = release(m, true);
    if (m.pointerCount == 2 && m_kind == PointerKind::Touch) {
        m_pinching = true;
        m_pinchDistance = 0;
        for (PlatformInput &e : pinch(m, TouchPhase::Started))
            out.push_back(std::move(e));
    }
    return out;
}

// The last finger up, or the system took the touch: a pinch ends, the press is released.
std::vector<PlatformInput> MotionRouter::lifted(const Motion &m, bool followed)
{
    std::vector<PlatformInput> out;
    if (m_pinching)
        out = pinch(m, TouchPhase::Ended);
    m_pinching = false;
    m_ignoring = false;
    if (followed)
        return release(m, m.action == motion::Cancel);
    return out;
}

// A pinch's step around the two fingers' center: its scale relative to the step before (1 at its
// start and end, and while the fingers are on one point).
std::vector<PlatformInput> MotionRouter::pinch(const Motion &m, TouchPhase phase)
{
    const Point center{(m.position.x + m.second.x) / 2, (m.position.y + m.second.y) / 2};
    const float distance = std::hypot(m.second.x - m.position.x, m.second.y - m.position.y);
    float scale = 1;
    if (phase == TouchPhase::Moved && m_pinchDistance > 0 && distance > 0)
        scale = distance / m_pinchDistance;
    if (phase != TouchPhase::Ended)
        m_pinchDistance = distance;
    return {PinchEvent{center, scale, phase, modifiersFromMeta(m.metaState), PointerKind::Touch}};
}

// No press: a hovering mouse or pen, its leaving, the wheel.
std::vector<PlatformInput> MotionRouter::hovering(const Motion &m) const
{
    const Modifiers mods = modifiersFromMeta(m.metaState);
    switch (m.action) {
    case motion::HoverEnter:
    case motion::HoverMove: return {MouseMoveEvent{m.position, std::nullopt, mods, kindOf(m.toolType), m.time}};
    case motion::HoverExit: return {MouseExitEvent{m.position, mods}};
    case motion::Scroll:
        return {ScrollWheelEvent{
                m.position, {m.scroll.x * kWheelLine, -m.scroll.y * kWheelLine}, false, TouchPhase::Moved, mods}};
    default: return {};
    }
}

} // namespace brulion::atrament::droid
