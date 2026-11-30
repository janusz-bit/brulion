#include "wayland/waylandinput.h"

#include "cursor-shape-v1-client-protocol.h"

#include <xkbcommon/xkbcommon.h>

#include <linux/input-event-codes.h>

#include <algorithm>
#include <cmath>
#include <string>

namespace brulion::atrament::wayland {

namespace {

struct KeyName {
    std::uint32_t keysym;
    const char16_t *name;
};
constexpr KeyName kKeyNames[] = {
        {XKB_KEY_Return, u"enter"},
        {XKB_KEY_KP_Enter, u"enter"},
        {XKB_KEY_Escape, u"escape"},
        {XKB_KEY_Tab, u"tab"},
        {XKB_KEY_ISO_Left_Tab, u"tab"},
        {XKB_KEY_BackSpace, u"backspace"},
        {XKB_KEY_Delete, u"delete"},
        {XKB_KEY_KP_Delete, u"delete"},
        {XKB_KEY_Insert, u"insert"},
        {XKB_KEY_Home, u"home"},
        {XKB_KEY_KP_Home, u"home"},
        {XKB_KEY_End, u"end"},
        {XKB_KEY_KP_End, u"end"},
        {XKB_KEY_Page_Up, u"pageup"},
        {XKB_KEY_KP_Page_Up, u"pageup"},
        {XKB_KEY_Page_Down, u"pagedown"},
        {XKB_KEY_KP_Page_Down, u"pagedown"},
        {XKB_KEY_Left, u"left"},
        {XKB_KEY_KP_Left, u"left"},
        {XKB_KEY_Right, u"right"},
        {XKB_KEY_KP_Right, u"right"},
        {XKB_KEY_Up, u"up"},
        {XKB_KEY_KP_Up, u"up"},
        {XKB_KEY_Down, u"down"},
        {XKB_KEY_KP_Down, u"down"},
        {XKB_KEY_space, u"space"},
        {XKB_KEY_Menu, u"menu"},
};

bool printable(std::u16string_view text)
{
    return !text.empty() && std::none_of(text.begin(), text.end(), [](char16_t c) { return c < 0x20 || c == 0x7f; });
}

// The key's own character (lower-case): what xkb gives for the keysym without modifiers.
std::u16string characterOf(std::uint32_t keysym)
{
    const std::uint32_t lower = xkb_keysym_to_lower(keysym);
    const std::uint32_t c = xkb_keysym_to_utf32(lower);
    if (c < 0x20 || c == 0x7f)
        return {};
    if (c < 0x10000)
        return std::u16string(1, char16_t(c));
    const std::uint32_t v = c - 0x10000;
    return {char16_t(0xd800 + (v >> 10)), char16_t(0xdc00 + (v & 0x3ff))};
}

} // namespace

Keystroke keystrokeFromKeysym(std::uint32_t keysym, Modifiers modifiers, std::u16string_view text)
{
    Keystroke k;
    k.modifiers = modifiers;
    const auto named = std::find_if(std::begin(kKeyNames), std::end(kKeyNames),
                                    [keysym](const KeyName &n) { return n.keysym == keysym; });
    if (named != std::end(kKeyNames)) {
        k.key = named->name;
    } else if (keysym >= XKB_KEY_F1 && keysym <= XKB_KEY_F35) {
        k.key = u"f";
        for (const char c : std::to_string(keysym - XKB_KEY_F1 + 1))
            k.key += char16_t(c);
    } else {
        k.key = characterOf(keysym);
    }
    // Text that the key types: never control characters, never with Ctrl or Super.
    if (printable(text) && !modifiers.control && !modifiers.platform)
        k.keyChar = std::u16string(text);
    return k;
}

std::uint32_t cursorShapeOf(CursorStyle style)
{
    // In CursorStyle's order.
    static constexpr std::uint32_t kShapes[] = {
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_DEFAULT,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_TEXT,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_POINTER,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_CROSSHAIR,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_GRAB,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_GRABBING,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_EW_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_NS_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_COL_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_ROW_RESIZE,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_NOT_ALLOWED,
            WP_CURSOR_SHAPE_DEVICE_V1_SHAPE_WAIT,
            0, // None
    };
    static_assert(std::size(kShapes) == std::size_t(CursorStyle::None) + 1);
    return kShapes[std::size_t(style)];
}

std::optional<MouseButton> buttonFromCode(std::uint32_t code)
{
    switch (code) {
    case BTN_LEFT: return MouseButton::Left;
    case BTN_RIGHT: return MouseButton::Right;
    case BTN_MIDDLE: return MouseButton::Middle;
    case BTN_SIDE: return MouseButton::Back;
    case BTN_EXTRA: return MouseButton::Forward;
    default: return std::nullopt;
    }
}

Point wheelDelta(int axis, double value)
{
    if (axis == 0)
        return {0, float(value)};
    if (axis == 1)
        return {float(value), 0};
    return {};
}

int ClickCounter::press(Point p, MouseButton button, std::chrono::steady_clock::time_point now,
                        std::chrono::milliseconds interval, float slop)
{
    const float distance = std::abs(p.x - lastPosition.x) + std::abs(p.y - lastPosition.y);
    count = lastButton == button && now - last <= interval && distance < slop ? count + 1 : 1;
    last = now;
    lastPosition = p;
    lastButton = button;
    return count;
}

namespace {

void appendUtf16(std::u16string &out, char32_t c)
{
    if (c < 0x10000) {
        out += char16_t(c);
        return;
    }
    c -= 0x10000;
    out += char16_t(0xd800 + (c >> 10));
    out += char16_t(0xdc00 + (c & 0x3ff));
}

// The length of a UTF-8 sequence its first byte starts (0: not a first byte).
int sequenceLength(unsigned char first)
{
    constexpr struct {
        unsigned char mask, value;
        int length;
    } kForms[] = {{0x80, 0x00, 1}, {0xe0, 0xc0, 2}, {0xf0, 0xe0, 3}, {0xf8, 0xf0, 4}};
    for (const auto &f : kForms)
        if ((first & f.mask) == f.value)
            return f.length;
    return 0;
}

// The code point at `at` of `text` (U+FFFD for a broken one), `at` past it.
char32_t decodeUtf8(std::string_view text, std::size_t &at)
{
    const auto first = static_cast<unsigned char>(text[at++]);
    const int length = sequenceLength(first);
    if (length == 0 || at + std::size_t(length - 1) > text.size())
        return U'\ufffd';
    char32_t c = first & (0x7fu >> length);
    for (int k = 1; k < length; ++k) {
        const auto next = static_cast<unsigned char>(text[at]);
        if ((next & 0xc0) != 0x80)
            return U'\ufffd';
        c = (c << 6) | (next & 0x3fu);
        ++at;
    }
    return length == 1 ? char32_t(first) : c;
}

void appendUtf8(std::string &out, char32_t c)
{
    const int length = c < 0x80 ? 1 : c < 0x800 ? 2 : c < 0x10000 ? 3 : 4;
    constexpr unsigned char kLead[] = {0x00, 0x00, 0xc0, 0xe0, 0xf0};
    out += char(kLead[length] | (c >> (6 * (length - 1))));
    for (int k = length - 2; k >= 0; --k)
        out += char(0x80 | ((c >> (6 * k)) & 0x3f));
}

} // namespace

std::u16string utf16FromUtf8(std::string_view text)
{
    std::u16string out;
    for (std::size_t at = 0; at < text.size();)
        appendUtf16(out, decodeUtf8(text, at));
    return out;
}

std::string utf8FromUtf16(std::u16string_view text)
{
    std::string out;
    for (std::size_t i = 0; i < text.size(); ++i) {
        char32_t c = text[i];
        if (c >= 0xd800 && c < 0xdc00 && i + 1 < text.size()) {
            c = 0x10000 + ((c - 0xd800) << 10) + (text[++i] - 0xdc00);
        }
        appendUtf8(out, c);
    }
    return out;
}

void copyToArgb8888(const RasterTarget &frame, std::uint32_t *buffer, int strideBytes)
{
    const int stride = strideBytes / 4;
    for (int y = 0; y < frame.height; ++y) {
        std::uint32_t *row = buffer + std::size_t(y) * std::size_t(stride);
        for (int x = 0; x < frame.width; ++x) {
            const Pixel p = frame.at(x, y);
            row[x] = std::uint32_t(p.a) << 24 | std::uint32_t(p.r) << 16 | std::uint32_t(p.g) << 8 | p.b;
        }
    }
}

// --- InputRouter ---------------------------------------------------------------------------------

InputRouter::InputRouter() : m_xkb(xkb_context_new(XKB_CONTEXT_NO_FLAGS)) { }

InputRouter::~InputRouter()
{
    useKeymap(nullptr);
    xkb_context_unref(m_xkb);
}

void InputRouter::deliver(Target target, const PlatformInput &input) const
{
    if (target && send)
        send(target, input);
}

void InputRouter::pointerEnter(Target target, Point p)
{
    m_pointerTarget = target;
    m_pointer = p;
    deliver(target, MouseMoveEvent{p, m_pressed, m_modifiers});
}

void InputRouter::pointerLeave()
{
    deliver(m_pointerTarget, MouseExitEvent{m_pointer, m_modifiers});
    m_pointerTarget = nullptr;
}

void InputRouter::pointerMotion(Point p)
{
    m_pointer = p;
    deliver(m_pointerTarget, MouseMoveEvent{p, m_pressed, m_modifiers});
}

void InputRouter::pointerButton(std::uint32_t code, bool pressed)
{
    const std::optional<MouseButton> button = buttonFromCode(code);
    if (!button)
        return;
    if (pressed) {
        m_pressed = button;
        MouseDownEvent e;
        e.button = *button;
        e.position = m_pointer;
        e.modifiers = m_modifiers;
        e.clickCount = m_clicks.press(m_pointer, *button, now(), std::chrono::milliseconds(400));
        deliver(m_pointerTarget, e);
        return;
    }
    m_pressed.reset();
    MouseUpEvent e;
    e.button = *button;
    e.position = m_pointer;
    e.modifiers = m_modifiers;
    e.clickCount = m_clicks.count;
    deliver(m_pointerTarget, e);
}

void InputRouter::pointerAxis(int axis, double value)
{
    ScrollWheelEvent e;
    e.position = m_pointer;
    e.delta = wheelDelta(axis, value);
    e.modifiers = m_modifiers;
    deliver(m_pointerTarget, e);
}

void InputRouter::touchDown(Target target, std::int32_t id, Point p)
{
    if (m_finger)
        return; // (a second finger)
    m_finger = Finger{target, id, p};
    MouseDownEvent e;
    e.position = p;
    e.modifiers = m_modifiers;
    e.pointer = PointerKind::Touch;
    e.clickCount = m_clicks.press(p, MouseButton::Left, now(), std::chrono::milliseconds(400), kFingerSlop);
    deliver(target, e);
}

void InputRouter::touchMotion(std::int32_t id, Point p)
{
    if (!m_finger || m_finger->id != id)
        return;
    m_finger->position = p;
    MouseMoveEvent e;
    e.position = p;
    e.pressedButton = MouseButton::Left;
    e.modifiers = m_modifiers;
    e.pointer = PointerKind::Touch;
    deliver(m_finger->target, e);
}

void InputRouter::touchUp(std::int32_t id)
{
    if (m_finger && m_finger->id == id)
        endTouch(false);
}

void InputRouter::touchCancel()
{
    if (m_finger)
        endTouch(true);
}

void InputRouter::endTouch(bool cancelled)
{
    const Finger f = *m_finger;
    m_finger.reset();
    MouseUpEvent e;
    e.position = f.position;
    e.modifiers = m_modifiers;
    e.pointer = PointerKind::Touch;
    e.clickCount = m_clicks.count;
    e.cancelled = cancelled;
    deliver(f.target, e);
}

void InputRouter::useKeymap(xkb_keymap *keymap)
{
    stopRepeat();
    if (m_state)
        xkb_state_unref(m_state);
    if (m_keymap)
        xkb_keymap_unref(m_keymap);
    m_keymap = keymap;
    m_state = keymap ? xkb_state_new(keymap) : nullptr;
}

bool InputRouter::setKeymap(std::string_view text)
{
    xkb_keymap *keymap = xkb_keymap_new_from_buffer(m_xkb, text.data(), text.size(), XKB_KEYMAP_FORMAT_TEXT_V1,
                                                    XKB_KEYMAP_COMPILE_NO_FLAGS);
    if (!keymap)
        return false;
    useKeymap(keymap);
    return true;
}

bool InputRouter::setLayout(const char *layout)
{
    xkb_rule_names names{};
    names.layout = layout;
    xkb_keymap *keymap = xkb_keymap_new_from_names(m_xkb, &names, XKB_KEYMAP_COMPILE_NO_FLAGS);
    if (!keymap)
        return false;
    useKeymap(keymap);
    return true;
}

void InputRouter::keyboardEnter(Target target)
{
    m_keyboardTarget = target;
    if (target && activate)
        activate(target, true);
}

void InputRouter::keyboardLeave()
{
    stopRepeat();
    if (m_keyboardTarget && activate)
        activate(m_keyboardTarget, false);
    m_keyboardTarget = nullptr;
}

Keystroke InputRouter::keystroke(std::uint32_t evdev) const
{
    const xkb_keycode_t code = evdev + 8;
    char text[64] = {};
    xkb_state_key_get_utf8(m_state, code, text, sizeof text);
    return keystrokeFromKeysym(xkb_state_key_get_one_sym(m_state, code), m_modifiers, utf16FromUtf8(text));
}

void InputRouter::key(std::uint32_t evdev, bool pressed)
{
    if (!m_state)
        return;
    if (!pressed) {
        if (evdev == m_repeatKey)
            stopRepeat();
        deliver(m_keyboardTarget, KeyUpEvent{keystroke(evdev)});
        return;
    }
    deliver(m_keyboardTarget, KeyDownEvent{keystroke(evdev), false});
    stopRepeat();
    if (m_repeatRate > 0 && xkb_keymap_key_repeats(m_keymap, evdev + 8))
        startRepeat(evdev, std::chrono::milliseconds(m_repeatDelay));
}

void InputRouter::startRepeat(std::uint32_t evdev, std::chrono::milliseconds after)
{
    if (!schedule)
        return;
    m_repeatKey = evdev;
    m_repeatTimer = schedule(after, [this, evdev] {
        m_repeatTimer = 0;
        deliver(m_keyboardTarget, KeyDownEvent{keystroke(evdev), true});
        startRepeat(evdev, std::chrono::milliseconds(1000 / std::max(1, m_repeatRate)));
    });
}

void InputRouter::stopRepeat()
{
    if (m_repeatTimer && cancel)
        cancel(m_repeatTimer);
    m_repeatTimer = 0;
    m_repeatKey = 0;
}

void InputRouter::modifiers(std::uint32_t depressed, std::uint32_t latched, std::uint32_t locked, std::uint32_t group)
{
    if (!m_state)
        return;
    xkb_state_update_mask(m_state, depressed, latched, locked, 0, 0, group);
    auto on = [this](const char *name) {
        return xkb_state_mod_name_is_active(m_state, name, XKB_STATE_MODS_EFFECTIVE) > 0;
    };
    m_modifiers.control = on(XKB_MOD_NAME_CTRL);
    m_modifiers.shift = on(XKB_MOD_NAME_SHIFT);
    m_modifiers.alt = on(XKB_MOD_NAME_ALT);
    m_modifiers.platform = on(XKB_MOD_NAME_LOGO);
    deliver(m_keyboardTarget, ModifiersChangedEvent{m_modifiers});
}

void InputRouter::repeatInfo(int rate, int delay)
{
    m_repeatRate = rate;
    m_repeatDelay = delay;
}

void InputRouter::forget(Target target)
{
    if (m_pointerTarget == target)
        m_pointerTarget = nullptr;
    if (m_keyboardTarget == target) {
        stopRepeat();
        m_keyboardTarget = nullptr;
    }
    if (m_finger && m_finger->target == target)
        m_finger.reset();
}

} // namespace brulion::atrament::wayland
