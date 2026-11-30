#include "web/webinput.h"

#include "base/textdiff.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <iterator>

namespace brulion::atrament::web {

namespace {

// CSS cursors in CursorStyle's order.
constexpr std::string_view kCursors[] = {
        "default",   "text",       "pointer",    "crosshair",   "grab", "grabbing", "ew-resize",
        "ns-resize", "col-resize", "row-resize", "not-allowed", "wait", "none",
};
static_assert(std::size(kCursors) == std::size_t(CursorStyle::None) + 1);

struct KeyName {
    std::u16string_view dom;
    std::u16string_view name;
};

constexpr std::array kKeyNames{
        KeyName{u"Enter", u"enter"},         KeyName{u"Escape", u"escape"},    KeyName{u"Tab", u"tab"},
        KeyName{u"Backspace", u"backspace"}, KeyName{u"Delete", u"delete"},    KeyName{u"Insert", u"insert"},
        KeyName{u"Home", u"home"},           KeyName{u"End", u"end"},          KeyName{u"PageUp", u"pageup"},
        KeyName{u"PageDown", u"pagedown"},   KeyName{u"ArrowLeft", u"left"},   KeyName{u"ArrowRight", u"right"},
        KeyName{u"ArrowUp", u"up"},          KeyName{u"ArrowDown", u"down"},   KeyName{u" ", u"space"},
        KeyName{u"ContextMenu", u"menu"},    KeyName{u"BrowserBack", u"back"},
};

bool isAsciiUpper(char16_t c)
{
    return c >= u'A' && c <= u'Z';
}
bool isAsciiLower(char16_t c)
{
    return c >= u'a' && c <= u'z';
}
bool isDigit(char16_t c)
{
    return c >= u'0' && c <= u'9';
}

// A named key value of the DOM ("Enter", "F5", "AltGraph"): ASCII letters and digits, more than
// one, the first upper-case. Anything else is the text the key types.
bool isNamedValue(std::u16string_view key)
{
    return key.size() > 1 && isAsciiUpper(key[0]) && std::all_of(key.begin(), key.end(), [](char16_t c) {
               return isAsciiUpper(c) || isAsciiLower(c) || isDigit(c);
           });
}

// "F1" … "F24" → "f1" … "f24".
std::optional<std::u16string> functionKey(std::u16string_view key)
{
    if (key.size() < 2 || key.size() > 3 || key[0] != u'F' || !std::all_of(key.begin() + 1, key.end(), isDigit))
        return std::nullopt;
    return u"f" + std::u16string(key.substr(1));
}

// Latin Extended-A's pairs: upper case even, lower odd — but odd, even between U+0139 and U+0148
// and from U+0179 (Ĺ … ň, Ź Ż Ž); U+0130 (İ), U+0138 (ĸ), U+0149 (ŉ) and U+0178 (Ÿ) are none.
char16_t lowerExtendedA(char16_t c)
{
    static constexpr char16_t kUnpaired[] = {0x130, 0x138, 0x149, 0x178};
    if (std::find(std::begin(kUnpaired), std::end(kUnpaired), c) != std::end(kUnpaired))
        return c;
    const bool oddPairs = (c >= 0x139 && c <= 0x148) || c >= 0x179;
    const bool upper = oddPairs ? c % 2 == 1 : c % 2 == 0;
    return upper ? char16_t(c + 1) : c;
}

// Upper-case letters a fixed distance below their lower case: ASCII, Latin-1 (not ×), Greek (not
// the gap at U+03A2), Cyrillic А–Я; Cyrillic Ѐ–Џ.
bool isPlainUpper(char16_t c)
{
    return isAsciiUpper(c) || (c >= 0xC0 && c <= 0xDE && c != 0xD7) || (c >= 0x391 && c <= 0x3AB && c != 0x3A2)
           || (c >= 0x410 && c <= 0x42F);
}

// The lower case of the letters a keyboard has (Latin, Latin-1, Latin Extended-A with Polish,
// Greek, Cyrillic); others as they are.
char16_t lowerCase(char16_t c)
{
    if (isPlainUpper(c))
        return char16_t(c + 0x20);
    if (c >= 0x400 && c <= 0x40F)
        return char16_t(c + 0x50);
    if (c >= 0x100 && c < 0x17F) // (U+017F, ſ, has no pair)
        return lowerExtendedA(c);
    return c;
}

std::u16string lowerCase(std::u16string_view text)
{
    std::u16string out;
    for (const char16_t c : text)
        out += lowerCase(c);
    return out;
}

bool isAsciiAlnum(std::u16string_view text)
{
    return text.size() == 1 && (isAsciiLower(text[0]) || isAsciiUpper(text[0]) || isDigit(text[0]));
}

// The key's position as a letter or a digit ("KeyC" → c, "Digit1" → 1), for shortcuts on layouts
// whose keys type other letters.
std::optional<std::u16string> positionName(std::u16string_view code)
{
    if (code.size() == 4 && code.starts_with(u"Key") && isAsciiUpper(code[3]))
        return std::u16string(1, lowerCase(code[3]));
    if (code.size() == 6 && code.starts_with(u"Digit") && isDigit(code[5]))
        return std::u16string(1, code[5]);
    return std::nullopt;
}

std::optional<std::u16string> nameOf(std::u16string_view key)
{
    const auto named =
            std::find_if(kKeyNames.begin(), kKeyNames.end(), [key](const KeyName &n) { return n.dom == key; });
    if (named != kKeyNames.end())
        return std::u16string(named->name);
    if (auto f = functionKey(key))
        return f;
    if (key.empty() || isNamedValue(key))
        return std::nullopt; // a modifier, a dead key, the input method's, or one we do not know
    return lowerCase(key);
}

// A key value that is the text the key types (not a named key, not the space).
bool typesText(std::u16string_view key)
{
    return !isNamedValue(key) && key != u" ";
}

EventTime eventTime(double ms)
{
    return EventTime(std::llround(std::max(0.0, ms)));
}

} // namespace

std::optional<PixelRect> putRect(std::optional<Rect> damage, int width, int height, bool resized)
{
    if (!damage || resized)
        return PixelRect{0, 0, width, height};
    const Rect r = damage->roundedOut().intersected(Rect::fromXYWH(0, 0, float(width), float(height)));
    if (r.isEmpty())
        return std::nullopt;
    return PixelRect{int(r.left()), int(r.top()), int(r.width()), int(r.height())};
}

bool isTouchpadPinch(unsigned mask, int deltaMode, double deltaY)
{
    const bool fractional = deltaY != std::trunc(deltaY);
    return modifiersFromMask(mask).control && deltaMode == 0 && (fractional || std::abs(deltaY) < 50);
}

float pinchScale(double deltaY)
{
    return float(std::exp(-deltaY / 100));
}

std::optional<FileInputOptions> fileInputOptions(const FilePickRequest &request)
{
    using Kind = FilePickRequest::Kind;
    if (request.kind == Kind::SaveFile)
        return std::nullopt;
    FileInputOptions o;
    for (const std::u16string &type : request.mimeTypes)
        o.accept += (o.accept.empty() ? u"" : u",") + type;
    o.directory = request.kind == Kind::OpenFolder;
    o.multiple = request.kind != Kind::OpenFile;
    return o;
}

std::pair<int, int> fitWithin(int width, int height, int maxSide)
{
    const int longer = std::max(width, height);
    if (maxSide <= 0 || longer <= maxSide)
        return {width, height};
    const double k = double(maxSide) / longer;
    return {std::max(1, int(std::lround(width * k))), std::max(1, int(std::lround(height * k)))};
}

std::vector<std::string> linesOf(std::string_view text)
{
    std::vector<std::string> lines;
    for (std::size_t start = 0; start < text.size();) {
        const std::size_t end = std::min(text.find('\n', start), text.size());
        if (end > start)
            lines.emplace_back(text.substr(start, end - start));
        start = end + 1;
    }
    return lines;
}

DropActions dropActionsFromDom(std::string_view effectAllowed)
{
    static constexpr std::pair<std::string_view, DropActions> kEffects[] = {
            {"copy", DropActions(DropAction::Copy)},
            {"move", DropActions(DropAction::Move)},
            {"link", DropActions(DropAction::Link)},
            {"copyMove", dropActions({DropAction::Copy, DropAction::Move})},
            {"copyLink", dropActions({DropAction::Copy, DropAction::Link})},
            {"linkMove", dropActions({DropAction::Link, DropAction::Move})},
            {"all", dropActions({DropAction::Copy, DropAction::Move, DropAction::Link})},
            {"uninitialized", dropActions({DropAction::Copy, DropAction::Move, DropAction::Link})},
    };
    for (const auto &[name, actions] : kEffects)
        if (name == effectAllowed)
            return actions;
    return 0;
}

std::vector<std::string> dragTypesFromDom(std::string_view types)
{
    std::vector<std::string> out;
    for (std::string type : linesOf(types)) {
        if (type == "Files")
            type = "text/uri-list";
        if (std::find(out.begin(), out.end(), type) == out.end())
            out.push_back(std::move(type));
    }
    return out;
}

void premultiply(std::vector<std::uint8_t> &rgba)
{
    for (std::size_t i = 0; i + 3 < rgba.size(); i += 4) {
        const unsigned a = rgba[i + 3];
        for (std::size_t c = 0; c < 3; ++c)
            rgba[i + c] = std::uint8_t((rgba[i + c] * a + 127) / 255);
    }
}

Appearance appearanceFromMask(unsigned mask)
{
    Appearance a;
    a.dark = mask & AppearanceDark;
    a.reducedMotion = mask & AppearanceReducedMotion;
    a.highContrast = mask & AppearanceHighContrast;
    return a;
}

Modifiers modifiersFromMask(unsigned mask)
{
    Modifiers m;
    const bool altGraph = mask & ModAltGraph;
    m.control = (mask & ModCtrl) && !altGraph;
    m.alt = (mask & ModAlt) && !altGraph;
    m.shift = mask & ModShift;
    m.platform = mask & ModMeta;
    return m;
}

std::optional<Keystroke> keystrokeFromDom(std::u16string_view key, std::u16string_view code, Modifiers modifiers)
{
    std::optional<std::u16string> name = nameOf(key);
    if (!name)
        return std::nullopt;
    const bool shortcut = modifiers.control || modifiers.platform;
    Keystroke k;
    k.modifiers = modifiers;
    k.key = shortcut && typesText(key) && !isAsciiAlnum(key) ? positionName(code).value_or(*name) : *name;
    if (!shortcut && (typesText(key) || key == u" "))
        k.keyChar = std::u16string(key);
    return k;
}

std::optional<MouseButton> buttonFromDom(int button)
{
    switch (button) {
    case 0: return MouseButton::Left;
    case 1: return MouseButton::Middle;
    case 2: return MouseButton::Right;
    case 3: return MouseButton::Back;
    case 4: return MouseButton::Forward;
    default: return std::nullopt;
    }
}

Point wheelDelta(double dx, double dy, int deltaMode, Size viewport)
{
    switch (deltaMode) {
    case 0: return {float(dx), float(dy)};
    case 1: return {float(dx * 40), float(dy * 40)};
    case 2: return {float(dx * viewport.width), float(dy * viewport.height)};
    default: return {};
    }
}

std::string_view cssCursor(CursorStyle cursor)
{
    return nameAt(kCursors, std::size_t(cursor), kCursors[0]);
}

// --- WebInput -------------------------------------------------------------------------------------

bool WebInput::mouse(MouseAction action, Point position, int button, int detail, unsigned mask, double time)
{
    m_pointer = position;
    m_modifiers = modifiersFromMask(mask);
    if (action == MouseAction::Leave)
        return deliver(MouseExitEvent{position, m_modifiers});
    if (action == MouseAction::Move)
        return deliver(MouseMoveEvent{position, m_pressed, m_modifiers, PointerKind::Mouse, eventTime(time)});
    const std::optional<MouseButton> b = buttonFromDom(button);
    if (!b)
        return false;
    // (A click count of 0: an event a script made.)
    const int clicks = std::max(1, detail);
    if (action == MouseAction::Down) {
        m_pressed = b;
        return deliver(MouseDownEvent{*b, position, m_modifiers, clicks, PointerKind::Mouse, eventTime(time)});
    }
    m_pressed.reset();
    return deliver(MouseUpEvent{*b, position, m_modifiers, clicks, PointerKind::Mouse, eventTime(time)});
}

bool WebInput::touch(TouchAction action, Point position, double time)
{
    m_pointer = position;
    m_touching = action == TouchAction::Start || action == TouchAction::Move;
    const EventTime t = eventTime(time);
    if (action == TouchAction::Move)
        return deliver(MouseMoveEvent{position, MouseButton::Left, m_modifiers, PointerKind::Touch, t});
    if (action == TouchAction::Start) {
        MouseDownEvent e;
        e.position = position;
        e.pointer = PointerKind::Touch;
        e.time = t;
        return deliver(e);
    }
    MouseUpEvent e;
    e.position = position;
    e.pointer = PointerKind::Touch;
    e.time = t;
    e.cancelled = action == TouchAction::Cancel;
    return deliver(e);
}

bool WebInput::wheel(Point position, double dx, double dy, int deltaMode, unsigned mask, Size viewport)
{
    m_pointer = position;
    m_modifiers = modifiersFromMask(mask);
    ScrollWheelEvent e;
    e.position = position;
    e.delta = wheelDelta(dx, dy, deltaMode, viewport);
    e.modifiers = m_modifiers;
    return deliver(e);
}

bool WebInput::key(bool down, std::u16string_view key, std::u16string_view code, unsigned mask, bool repeat)
{
    const Modifiers before = m_modifiers;
    m_modifiers = modifiersFromMask(mask);
    const std::optional<Keystroke> k = keystrokeFromDom(key, code, m_modifiers);
    if (!k) {
        if (m_modifiers != before)
            deliver(ModifiersChangedEvent{m_modifiers});
        return false;
    }
    if (!down)
        return deliver(KeyUpEvent{*k});
    return deliver(KeyDownEvent{*k, repeat});
}

void WebInput::commit(std::u16string_view text)
{
    InputHandler *h = handler ? handler() : nullptr;
    if (h && (!text.empty() || h->markedRange()))
        h->replaceText(std::nullopt, text);
}

bool WebInput::deleteBackward()
{
    return stroke(Keystroke{{}, u"backspace", {}});
}

bool WebInput::paste(std::u16string_view text)
{
    if (setClipboard)
        setClipboard(text);
    Modifiers control;
    control.control = true;
    return stroke(Keystroke{control, u"v", {}});
}

bool WebInput::pinchStep(TouchPhase phase, Point center, float scale)
{
    m_pinchCenter = center;
    PinchEvent e;
    e.position = center;
    e.scale = scale;
    e.phase = phase;
    e.modifiers = m_modifiers;
    e.pointer = m_pinchPointer;
    return deliver(e);
}

bool WebInput::pinchWheel(Point position, double deltaY, unsigned mask)
{
    m_modifiers = modifiersFromMask(mask);
    if (!m_pinching) {
        m_pinching = true;
        m_pinchPointer = PointerKind::Mouse; // (a touchpad's: the cursor's hover stays)
        pinchStep(TouchPhase::Started, position, 1);
    }
    return pinchStep(TouchPhase::Moved, position, pinchScale(deltaY));
}

void WebInput::pinchEnd()
{
    if (!m_pinching)
        return;
    m_pinching = false;
    pinchStep(TouchPhase::Ended, m_pinchCenter, 1);
}

bool WebInput::fingers(Point a, Point b, double time)
{
    const Point center{(a.x + b.x) / 2, (a.y + b.y) / 2};
    const float distance = std::hypot(b.x - a.x, b.y - a.y);
    if (!m_pinching) {
        if (m_touching)
            touch(TouchAction::Cancel, m_pointer, time); // the first finger's drag or tap: no more
        m_pinching = true;
        m_pinchPointer = PointerKind::Touch; // (fingers': no hover after it)
        m_pinchDistance = distance;
        return pinchStep(TouchPhase::Started, center, 1);
    }
    const float scale = m_pinchDistance > 0 ? distance / m_pinchDistance : 1;
    m_pinchDistance = distance;
    return pinchStep(TouchPhase::Moved, center, scale);
}

TextMirror WebInput::mirror(int radius) const
{
    InputHandler *h = handler ? handler() : nullptr;
    if (!h)
        return {};
    const InputHandler::Selection sel = h->selection().value_or(InputHandler::Selection{});
    const Range around = sel.range();
    const int from = std::max(0, around.start - radius);
    const int to = std::min(h->textLength(), around.end + radius);
    TextMirror m;
    m.base = from;
    m.text = h->textForRange({from, to});
    if (from == 0) {
        m.text.insert(m.text.begin(), u' ');
        m.base = -1;
    }
    m.anchor = sel.anchor - m.base;
    m.focus = sel.focus - m.base;
    return m;
}

void WebInput::mirrorEdited(const TextMirror &before, std::u16string_view after, int selectionStart, int selectionEnd,
                            std::optional<std::u16string_view> composition)
{
    InputHandler *h = handler ? handler() : nullptr;
    if (!h)
        return;
    const int sentinel = before.base < 0 ? 1 : 0; // (a mirror from the start has base -1, never 0)
    const int length = int(before.text.size());
    if (composition) {
        // The composition ends at the caret; what it covers of `before` is what it replaced.
        const int delta = int(after.size()) - length;
        const int start = std::clamp(selectionEnd - int(composition->size()), sentinel, length);
        const int end = std::clamp(selectionEnd - delta, start, length);
        h->replaceAndMarkText(Range{before.base + start, before.base + end}, *composition, std::nullopt);
        return;
    }
    const TextDifference d = textDifference(before.text, after);
    if (d.isEmpty())
        return;
    if (int(d.from) < sentinel) {
        deleteBackward(); // the sentinel: Backspace at the field's start
        return;
    }
    h->replaceText(Range{before.base + int(d.from), before.base + int(d.to)}, d.inserted);
    const int n = h->textLength();
    h->setSelection({std::clamp(before.base + selectionStart, 0, n), std::clamp(before.base + selectionEnd, 0, n)});
}

// The action within what the source allows; none otherwise.
DropAction WebInput::allowed(DropAction action) const
{
    return (m_dragAllowed & DropActions(action)) != 0 ? action : DropAction::None;
}

DropAction WebInput::dragEnter(Point position, std::string_view types, std::string_view effectAllowed)
{
    m_drop = {};
    m_dragAllowed = dropActionsFromDom(effectAllowed);
    const DragOffer offer{dragTypesFromDom(types), m_dragAllowed};
    m_dragAction = allowed(dragEntered ? dragEntered(position, offer) : DropAction::None);
    return m_dragAction;
}

DropAction WebInput::dragOver(Point position)
{
    m_dragAction = allowed(dragMoved ? dragMoved(position) : DropAction::None);
    return m_dragAction;
}

void WebInput::dragLeave()
{
    m_dragAction = DropAction::None;
    m_drop = {};
    if (dragLeft)
        dragLeft();
}

void WebInput::dropText(std::string mimeType, std::u16string text)
{
    m_drop.texts.emplace_back(std::move(mimeType), std::move(text));
}

bool WebInput::drop(Point position, std::string_view paths)
{
    DragData data = std::exchange(m_drop, {});
    const DropAction action = std::exchange(m_dragAction, DropAction::None);
    if (action == DropAction::None || !dropped)
        return false;
    data.files = linesOf(paths);
    return dropped(position, data, action);
}

bool WebInput::stroke(const Keystroke &k)
{
    const bool handled = deliver(KeyDownEvent{k, false});
    deliver(KeyUpEvent{k});
    return handled;
}

} // namespace brulion::atrament::web
