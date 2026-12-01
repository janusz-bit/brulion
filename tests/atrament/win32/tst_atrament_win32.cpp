// Atrament on Win32 without Qt (src/atrament/win32; docs/ATRAMENT.md "M4, Win32"): the pure parts
// without a window — virtual keys as the Qt host's Keystrokes (AltGr's Polish letters, Ctrl, the
// function keys), mouse messages, wheel notches, double and triple clicks, a frame's pixels in a
// DIB — and, with a desktop (Windows in CI, Wine on Linux), a window: the frame the CPU renderer
// drew on the screen and against its golden image, clicks and typed text through the window's
// messages, posted tasks and timers, the clipboard, the gallery's program with no Qt.
#include "check.h"

#include "gpu/gpupresenter.h"
#include "ui/atrament.h"
#include "ui/controls.h"
#include "ui/testplatform.h"
#include "win32/win32accessibility.h"
#include "win32/win32dragdrop.h"
#include "win32/win32input.h"
#include "win32/win32platform.h"
#include "win32/win32system.h"
#include "win32/win32tsf.h"

#include <windows.h>

// (After windows.h, which it needs.)
#include <imm.h>
#include <msctf.h>
#include <ole2.h>
#include <textstor.h>
#include <uiautomation.h>
#include <wincodec.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cstddef>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <thread>
#include <vector>

using namespace brulion::atrament;
using namespace brulion::atrament::win32;
using namespace std::chrono_literals;

namespace {

Modifiers mods(bool control, bool alt, bool shift)
{
    Modifiers m;
    m.control = control;
    m.alt = alt;
    m.shift = shift;
    return m;
}

Keystroke key(std::uint32_t vk, char16_t base, Modifiers m, std::u16string text, std::u16string lower = {})
{
    return keystrokeOf(KeyPress{vk, base, m, text, lower.empty() ? text : lower});
}

} // namespace

// --- the pure parts ------------------------------------------------------------------------------

TEST(namedKeys)
{
    const struct {
        std::uint32_t vk;
        const char16_t *name;
    } named[] = {{VK_RETURN, u"enter"},  {VK_ESCAPE, u"escape"}, {VK_TAB, u"tab"},   {VK_BACK, u"backspace"},
                 {VK_DELETE, u"delete"}, {VK_INSERT, u"insert"}, {VK_HOME, u"home"}, {VK_END, u"end"},
                 {VK_PRIOR, u"pageup"},  {VK_NEXT, u"pagedown"}, {VK_LEFT, u"left"}, {VK_RIGHT, u"right"},
                 {VK_UP, u"up"},         {VK_DOWN, u"down"},     {VK_APPS, u"menu"}, {VK_F1, u"f1"},
                 {VK_F5, u"f5"},         {VK_F12, u"f12"},       {VK_F24, u"f24"}};
    for (const auto &n : named) {
        const Keystroke k = key(n.vk, 0, {}, {});
        CHECK_EQ(k.key, std::u16string(n.name));
        CHECK(k.keyChar.empty());
    }
    // Enter, Tab, Backspace and Escape type control characters: never text.
    CHECK(key(VK_RETURN, u'\r', {}, u"\r").keyChar.empty());
    CHECK(key(VK_BACK, u'\b', {}, u"\b").keyChar.empty());
    CHECK(key(VK_ESCAPE, 0x1b, {}, u"\x1b").keyChar.empty());
}

TEST(spaceAndLetters)
{
    Keystroke k = key(VK_SPACE, u' ', {}, u" ");
    CHECK_EQ(k.key, std::u16string(u"space"));
    CHECK_EQ(k.keyChar, std::u16string(u" "));
    CHECK(key(VK_SPACE, u' ', mods(true, false, false), u" ").keyChar.empty());

    k = key('A', u'a', {}, u"a");
    CHECK_EQ(k.key, std::u16string(u"a"));
    CHECK_EQ(k.keyChar, std::u16string(u"a"));
    k = key('A', u'a', mods(false, false, true), u"A", u"a");
    CHECK_EQ(k.key, std::u16string(u"a")); // (the key lower-case, its text as typed)
    CHECK_EQ(k.keyChar, std::u16string(u"A"));
    CHECK(k.modifiers.shift);
    k = key('C', u'c', mods(true, false, false), u"\x03");
    CHECK_EQ(k.key, std::u16string(u"c"));
    CHECK(k.keyChar.empty());
    CHECK(k.modifiers.control);
    k = key('7', u'7', {}, u"7");
    CHECK_EQ(k.key, std::u16string(u"7"));
    k = key(VK_OEM_MINUS, u'-', {}, u"-");
    CHECK_EQ(k.key, std::u16string(u"-"));
    CHECK_EQ(k.keyChar, std::u16string(u"-"));
    // Ctrl and minus: the key's own character names it, though Ctrl types nothing.
    k = key(VK_OEM_MINUS, u'-', mods(true, false, false), {});
    CHECK_EQ(k.toString(), std::u16string(u"ctrl--"));
}

TEST(altGrPolishLetters)
{
    // Polish (programmer's): AltGr+A types ą, AltGr+Shift+Z Ż; Windows reports Ctrl+Alt held.
    Keystroke k = key('A', u'a', mods(true, true, false), u"ą");
    CHECK_EQ(k.key, std::u16string(u"ą"));
    CHECK_EQ(k.keyChar, std::u16string(u"ą"));
    CHECK(!k.modifiers.control);
    CHECK(!k.modifiers.alt);
    k = key('Z', u'z', mods(true, true, true), u"Ż", u"ż");
    CHECK_EQ(k.key, std::u16string(u"ż"));
    CHECK_EQ(k.keyChar, std::u16string(u"Ż"));
    CHECK(k.modifiers.shift);
    // Ctrl+Alt+a typing nothing is a shortcut.
    k = key('A', u'a', mods(true, true, false), {});
    CHECK_EQ(k.toString(), std::u16string(u"ctrl-alt-a"));
    CHECK(k.keyChar.empty());
    // Alt alone (a menu's accelerator, WM_SYSCHAR) types nothing either.
    k = key('F', u'f', mods(false, true, false), u"f");
    CHECK(k.modifiers.alt);
    CHECK(k.keyChar.empty());
}

TEST(packetAndDeadKeys)
{
    // VK_PACKET: a character sent with SendInput's KEYEVENTF_UNICODE (an on-screen keyboard).
    Keystroke k = key(VK_PACKET, 0, {}, u"ż");
    CHECK_EQ(k.key, std::u16string(u"ż"));
    CHECK_EQ(k.keyChar, std::u16string(u"ż"));
    // An emoji: two UTF-16 units, one key.
    k = key(VK_PACKET, 0, {}, u"\U0001F600");
    CHECK_EQ(k.keyChar, std::u16string(u"\U0001F600"));
    // A dead key's press types nothing yet: named by its own character.
    k = key(VK_OEM_7, u'\'', {}, {});
    CHECK_EQ(k.key, std::u16string(u"'"));
    CHECK(k.keyChar.empty());
    // A key Atrament has no name for.
    CHECK(key(VK_VOLUME_UP, 0, {}, {}).key.empty());
}

TEST(modifiersFromKeyState)
{
    CHECK(modifiersOf([](std::uint32_t) { return false; }) == Modifiers{});
    const Modifiers m = modifiersOf([](std::uint32_t vk) { return vk == VK_CONTROL || vk == VK_SHIFT; });
    CHECK(m.control && m.shift && !m.alt && !m.platform);
    CHECK(modifiersOf([](std::uint32_t vk) { return vk == VK_MENU; }).alt);
    CHECK(modifiersOf([](std::uint32_t vk) { return vk == VK_LWIN; }).platform);
    CHECK(modifiersOf([](std::uint32_t vk) { return vk == VK_RWIN; }).platform);
}

TEST(buttons)
{
    const struct {
        std::uint32_t message;
        std::uint32_t xbutton;
        MouseButton button;
        bool down;
    } rows[] = {{WM_LBUTTONDOWN, 0, MouseButton::Left, true},
                {WM_LBUTTONUP, 0, MouseButton::Left, false},
                {WM_RBUTTONDOWN, 0, MouseButton::Right, true},
                {WM_RBUTTONUP, 0, MouseButton::Right, false},
                {WM_MBUTTONDOWN, 0, MouseButton::Middle, true},
                {WM_MBUTTONUP, 0, MouseButton::Middle, false},
                {WM_XBUTTONDOWN, XBUTTON1, MouseButton::Back, true},
                {WM_XBUTTONUP, XBUTTON1, MouseButton::Back, false},
                {WM_XBUTTONDOWN, XBUTTON2, MouseButton::Forward, true},
                {WM_XBUTTONUP, XBUTTON2, MouseButton::Forward, false}};
    for (const auto &r : rows) {
        const auto b = buttonOf(r.message, r.xbutton);
        CHECK(b.has_value());
        if (b) {
            CHECK_EQ(b->button, r.button);
            CHECK_EQ(b->down, r.down);
        }
    }
    CHECK(!buttonOf(WM_MOUSEMOVE, 0));
    CHECK(!buttonOf(WM_XBUTTONDOWN, 7));
    CHECK(!buttonOf(WM_LBUTTONDBLCLK, 0)); // (the class has no CS_DBLCLKS: never sent)
}

TEST(wheel)
{
    // A notch towards the user scrolls down: 3 lines of 40 px.
    Point d = wheelDelta(-WHEEL_DELTA, false, 3, 600);
    CHECK_EQ(d.x, 0.0f);
    CHECK_EQ(d.y, 120.0f);
    CHECK_EQ(wheelDelta(WHEEL_DELTA, false, 3, 600).y, -120.0f);
    // A precise wheel's part of a notch.
    CHECK_EQ(wheelDelta(-30, false, 3, 600).y, 30.0f);
    // Sideways: tilted right scrolls right.
    d = wheelDelta(WHEEL_DELTA, true, 3, 600);
    CHECK_EQ(d.x, 120.0f);
    CHECK_EQ(d.y, 0.0f);
    // A page a notch.
    CHECK_EQ(wheelDelta(-WHEEL_DELTA, false, WHEEL_PAGESCROLL, 600).y, 600.0f);
    CHECK_EQ(wheelDelta(-WHEEL_DELTA, false, 0, 600).y, 0.0f);
}

TEST(clickCounts)
{
    ClickCounter c;
    const auto t = std::chrono::steady_clock::time_point{} + 10s;
    const Size slop{4, 4};
    CHECK_EQ(c.press({10, 10}, MouseButton::Left, t, 500ms, slop), 1);
    CHECK_EQ(c.press({11, 12}, MouseButton::Left, t + 200ms, 500ms, slop), 2);
    CHECK_EQ(c.press({11, 12}, MouseButton::Left, t + 400ms, 500ms, slop), 3);
    // Too late, too far, another button: one again.
    CHECK_EQ(c.press({11, 12}, MouseButton::Left, t + 901ms, 500ms, slop), 1);
    CHECK_EQ(c.press({11, 12}, MouseButton::Left, t + 1401ms, 500ms, slop), 2);
    CHECK_EQ(c.press({14, 12}, MouseButton::Left, t + 1500ms, 500ms, slop), 1);
    CHECK_EQ(c.press({14, 12}, MouseButton::Right, t + 1600ms, 500ms, slop), 1);
    // The rectangle is centred on the last press: half its size each way.
    CHECK_EQ(c.press({16, 14}, MouseButton::Right, t + 1700ms, 500ms, slop), 2);
    CHECK_EQ(c.press({16, 11}, MouseButton::Right, t + 1800ms, 500ms, slop), 1);
    // Exactly the double-click time still counts.
    CHECK_EQ(c.press({16, 11}, MouseButton::Right, t + 2300ms, 500ms, slop), 2);
}

TEST(pixelsIntoDib)
{
    RasterTarget frame;
    frame.resize(2, 2);
    frame.at(0, 0) = Pixel{0xff, 0x80, 0x00, 0xff};
    frame.at(1, 0) = Pixel{0x10, 0x20, 0x30, 0x40};
    frame.at(0, 1) = Pixel{0, 0, 0xff, 0xff};
    frame.at(1, 1) = Pixel{1, 2, 3, 4};
    std::uint32_t dib[6] = {0, 0, 0xdeadbeef, 0, 0, 0xdeadbeef}; // (rows of three words: padding)
    copyToDib(frame, dib, 12);
    CHECK_EQ(dib[0], 0xffff8000u);
    CHECK_EQ(dib[1], 0x40102030u);
    CHECK_EQ(dib[2], 0xdeadbeefu);
    CHECK_EQ(dib[3], 0xff0000ffu);
    CHECK_EQ(dib[4], 0x04010203u);
    CHECK_EQ(dib[5], 0xdeadbeefu);
}

TEST(cursors)
{
    CHECK_EQ(cursorIdOf(CursorStyle::Arrow), 32512u);
    CHECK_EQ(cursorIdOf(CursorStyle::IBeam), 32513u);
    CHECK_EQ(cursorIdOf(CursorStyle::PointingHand), 32649u);
    CHECK_EQ(cursorIdOf(CursorStyle::Crosshair), 32515u);
    CHECK_EQ(cursorIdOf(CursorStyle::OpenHand), 32649u);
    CHECK_EQ(cursorIdOf(CursorStyle::ClosedHand), 32646u);
    CHECK_EQ(cursorIdOf(CursorStyle::ResizeLeftRight), 32644u);
    CHECK_EQ(cursorIdOf(CursorStyle::ResizeColumn), 32644u);
    CHECK_EQ(cursorIdOf(CursorStyle::ResizeUpDown), 32645u);
    CHECK_EQ(cursorIdOf(CursorStyle::ResizeRow), 32645u);
    CHECK_EQ(cursorIdOf(CursorStyle::NotAllowed), 32648u);
    CHECK_EQ(cursorIdOf(CursorStyle::Wait), 32514u);
    CHECK_EQ(cursorIdOf(CursorStyle::None), 0u);
}

TEST(appearance)
{
    const auto a = [](bool dark, bool reducedMotion, bool highContrast, float textScale = 1) {
        Appearance x;
        x.dark = dark;
        x.reducedMotion = reducedMotion;
        x.highContrast = highContrast;
        x.textScale = textScale;
        return x;
    };
    // Nothing set: light, animated, text at 100 %.
    CHECK(appearanceFrom(std::nullopt, 0, true, std::nullopt) == Appearance{});
    CHECK(appearanceFrom(1u, 0, true, 100u) == Appearance{});
    CHECK(appearanceFrom(0u, 0, true, std::nullopt) == a(true, false, false));
    // Animations off: reduced motion.
    CHECK(appearanceFrom(1u, 0, false, std::nullopt) == a(false, true, false));
    // A contrast theme: its own colours (not dark), whatever the apps' setting; other flags alone
    // (HCF_AVAILABLE) are not one.
    CHECK(appearanceFrom(0u, HCF_HIGHCONTRASTON | HCF_AVAILABLE, true, std::nullopt) == a(false, false, true));
    CHECK(appearanceFrom(0u, HCF_AVAILABLE, true, std::nullopt) == a(true, false, false));
    // "Make text bigger" (Accessibility → Text size: 100–225 %), clamped.
    CHECK(appearanceFrom(1u, 0, true, 150u) == a(false, false, false, 1.5f));
    CHECK(appearanceFrom(1u, 0, true, 225u) == a(false, false, false, 2.25f));
    CHECK(appearanceFrom(1u, 0, true, 400u) == a(false, false, false, 2.25f));
    CHECK(appearanceFrom(1u, 0, true, 50u) == a(false, false, false, 1));
}

TEST(pointers)
{
    CHECK(pointerKindOf(PT_TOUCH) == std::optional<PointerKind>(PointerKind::Touch));
    CHECK(pointerKindOf(PT_PEN) == std::optional<PointerKind>(PointerKind::Pen));
    CHECK(!pointerKindOf(PT_MOUSE));
    CHECK(!pointerKindOf(PT_TOUCHPAD));
    CHECK(!pointerKindOf(PT_POINTER));
    // Windows' signature on the mouse messages it makes from a finger or a pen (the low byte varies).
    CHECK(madeFromTouchOrPen(0xFF515700));
    CHECK(madeFromTouchOrPen(0xFF515780));
    CHECK(!madeFromTouchOrPen(0));
    CHECK(!madeFromTouchOrPen(0xFF515600));
}

TEST(dropEffects)
{
    CHECK_EQ(actionsOfEffect(DROPEFFECT_NONE), DropActions(0));
    CHECK_EQ(actionsOfEffect(DROPEFFECT_COPY | DROPEFFECT_MOVE), dropActions({DropAction::Copy, DropAction::Move}));
    CHECK_EQ(actionsOfEffect(DROPEFFECT_LINK | DROPEFFECT_SCROLL), dropActions({DropAction::Link}));
    CHECK_EQ(effectOf(DropAction::Copy), std::uint32_t(DROPEFFECT_COPY));
    CHECK_EQ(effectOf(DropAction::Move), std::uint32_t(DROPEFFECT_MOVE));
    CHECK_EQ(effectOf(DropAction::Link), std::uint32_t(DROPEFFECT_LINK));
    CHECK_EQ(effectOf(DropAction::None), std::uint32_t(DROPEFFECT_NONE));
    // The element's choice where the source allows it, else no.
    CHECK_EQ(effectFor(DropAction::Move, DROPEFFECT_COPY | DROPEFFECT_MOVE), std::uint32_t(DROPEFFECT_MOVE));
    CHECK_EQ(effectFor(DropAction::Move, DROPEFFECT_COPY), std::uint32_t(DROPEFFECT_NONE));
    CHECK_EQ(effectFor(DropAction::None, DROPEFFECT_COPY), std::uint32_t(DROPEFFECT_NONE));
    // Paths: UTF-8 both ways, Polish and an emoji.
    const std::u16string path = u"C:\\Notatki\\Zażółć 😀.md";
    CHECK_EQ(utf16Of(utf8Of(path)), path);
    CHECK_EQ(utf8Of(u"ą"), std::string("\xc4\x85"));
}

TEST(fittedSizes)
{
    CHECK(fittedSize(400, 300, 0) == (PixelSize{400, 300}));
    CHECK(fittedSize(400, 300, 200) == (PixelSize{200, 150}));
    CHECK(fittedSize(300, 400, 200) == (PixelSize{150, 200}));
    CHECK(fittedSize(100, 50, 200) == (PixelSize{100, 50})); // (never enlarged)
    CHECK(fittedSize(4000, 3, 100) == (PixelSize{100, 1}));  // (never below a pixel)
    CHECK(fittedSize(333, 333, 100) == (PixelSize{100, 100}));
    CHECK(fittedSize(1001, 500, 100) == (PixelSize{100, 50}));
}

TEST(exifOrientations)
{
    CHECK_EQ(transformOfOrientation(1), std::uint32_t(WICBitmapTransformRotate0));
    CHECK_EQ(transformOfOrientation(2), std::uint32_t(WICBitmapTransformFlipHorizontal));
    CHECK_EQ(transformOfOrientation(3), std::uint32_t(WICBitmapTransformRotate180));
    CHECK_EQ(transformOfOrientation(4), std::uint32_t(WICBitmapTransformFlipVertical));
    CHECK_EQ(transformOfOrientation(5), std::uint32_t(WICBitmapTransformRotate90 | WICBitmapTransformFlipHorizontal));
    CHECK_EQ(transformOfOrientation(6), std::uint32_t(WICBitmapTransformRotate90));
    CHECK_EQ(transformOfOrientation(7), std::uint32_t(WICBitmapTransformRotate270 | WICBitmapTransformFlipHorizontal));
    CHECK_EQ(transformOfOrientation(8), std::uint32_t(WICBitmapTransformRotate270));
    CHECK_EQ(transformOfOrientation(0), std::uint32_t(WICBitmapTransformRotate0));
    CHECK_EQ(transformOfOrientation(9), std::uint32_t(WICBitmapTransformRotate0));
}

TEST(filterPatterns)
{
    CHECK(filterPatternOf(u"application/pdf") == u"*.pdf");
    CHECK(filterPatternOf(u"text/markdown") == u"*.md;*.markdown");
    CHECK(filterPatternOf(u"text/plain") == u"*.txt");
    CHECK(filterPatternOf(u"image/png") == u"*.png");
    CHECK(filterPatternOf(u"image/jpeg") == u"*.jpg;*.jpeg");
    CHECK(filterPatternOf(u"image/*") == u"*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.heic;*.heif;*.tif;*.tiff");
    CHECK(filterPatternOf(u"audio/*") == u"*.mp3;*.m4a;*.ogg;*.opus;*.wav;*.flac");
    CHECK(filterPatternOf(u"*/*").empty());
    CHECK(filterPatternOf(u"application/x-unknown").empty());
}

TEST(logicalPoints)
{
    const Point p = logicalPoint(150, 75, 1.5f);
    CHECK_EQ(p.x, 100.0f);
    CHECK_EQ(p.y, 50.0f);
    CHECK_EQ(logicalPoint(-3, 9, 1).x, -3.0f);
}

// --- UI Automation: the pure parts ---------------------------------------------------------------

TEST(controlTypes)
{
    const struct {
        Role role;
        long type;
    } rows[] = {
            {Role::Window, 50033},       {Role::Group, 50026},      {Role::Button, 50000},      {Role::CheckBox, 50002},
            {Role::RadioButton, 50013},  {Role::Switch, 50000},     {Role::Link, 50005},        {Role::Text, 50020},
            {Role::Heading, 50020},      {Role::TextInput, 50004},  {Role::List, 50008},        {Role::ListItem, 50007},
            {Role::Image, 50006},        {Role::ScrollView, 50033}, {Role::TabList, 50018},     {Role::Tab, 50019},
            {Role::MenuItem, 50011},     {Role::Separator, 50038},  {Role::ProgressBar, 50012}, {Role::Slider, 50015},
            {Role::Dialog, 50032},       {Role::Table, 50036},      {Role::Row, 50029},         {Role::Cell, 50029},
            {Role::ColumnHeader, 50035}, {Role::None, 50025}};
    for (const auto &r : rows)
        CHECK_EQ(controlTypeOf(r.role), r.type);
}

TEST(patterns)
{
    AccessibilityNode button;
    button.role = Role::Button;
    button.actions = actionBit(AccessibilityAction::Click) | actionBit(AccessibilityAction::Focus);
    CHECK(patternsOf(button) == (UiaPatterns{true, false, false, false}));

    AccessibilityNode box;
    box.role = Role::CheckBox;
    box.actions = actionBit(AccessibilityAction::Click);
    box.states.checkable = true;
    CHECK(patternsOf(box) == (UiaPatterns{false, true, false, false}));

    AccessibilityNode field;
    field.role = Role::TextInput;
    field.states.editable = true;
    field.actions = actionBit(AccessibilityAction::SetValue) | actionBit(AccessibilityAction::Focus);
    CHECK(patternsOf(field) == (UiaPatterns{false, false, true, false, true}));
    // An empty field still has a value: its text, "".
    field.value = u"";
    CHECK(patternsOf(field).value);

    AccessibilityNode slider;
    slider.role = Role::Slider;
    slider.hasRange = true;
    slider.value = u"40";
    slider.actions = actionBit(AccessibilityAction::Increment) | actionBit(AccessibilityAction::SetValue);
    CHECK(patternsOf(slider) == (UiaPatterns{false, false, false, true}));

    AccessibilityNode label;
    label.role = Role::Text;
    label.name = u"Zażółć";
    // A text node: its text by ranges (a reader's caret over a paragraph: attributes, units).
    CHECK(patternsOf(label) == (UiaPatterns{false, false, false, false, true}));
    CHECK(shownText(label) == u"Zażółć");
    CHECK(shownText(field).empty()); // (a field's is its value)
    AccessibilityNode link;
    link.role = Role::Link;
    link.actions = actionBit(AccessibilityAction::Click);
    link.value = u"https://example.org";
    CHECK(patternsOf(link) == (UiaPatterns{true, false, true, false}));

    // Expanding, being selected, scrolling: ExpandCollapse, SelectionItem, Scroll.
    AccessibilityNode more;
    more.role = Role::Button;
    more.actions = actionBit(AccessibilityAction::Click);
    more.states.expandable = true;
    CHECK(patternsOf(more).expandCollapse && patternsOf(more).invoke);
    AccessibilityNode tab;
    tab.role = Role::Tab;
    tab.states.selectable = true;
    CHECK(patternsOf(tab).selectionItem && !patternsOf(tab).expandCollapse);
    AccessibilityNode pane;
    pane.scrolls = true;
    CHECK(patternsOf(pane).scroll && !patternsOf(button).scroll);
}

TEST(liveRegionsAndValueWords)
{
    // A live region's politeness as UIA's LiveSetting; a slider whose value has words ("100 %")
    // also gives them through the Value pattern (its number stays RangeValue's), one whose words
    // are its number ("30") only RangeValue.
    CHECK_EQ(liveSettingOf(Live::Off), long(Off));
    CHECK_EQ(liveSettingOf(Live::Polite), long(Polite));
    CHECK_EQ(liveSettingOf(Live::Assertive), long(Assertive));
    AccessibilityNode slider;
    slider.role = Role::Slider;
    slider.hasRange = true;
    slider.value = u"1";
    slider.actions = actionBit(AccessibilityAction::SetValue);
    CHECK(!patternsOf(slider).value);
    CHECK(valueOf(slider) == u"1");
    slider.valueText = u"30";
    CHECK(!patternsOf(slider).value);
    slider.valueText = u"100 %";
    CHECK(patternsOf(slider).value && patternsOf(slider).rangeValue);
    CHECK(valueOf(slider) == u"100 %");
    AccessibilityNode field;
    field.role = Role::TextInput;
    field.value = u"Zażółć";
    CHECK(valueOf(field) == u"Zażółć");
}

TEST(eventsAsUiaCalls)
{
    // What each of the tree's events tells UI Automation (uiaEventsFor: the calls before they are
    // made — no client needed to read them).
    using Type = AccessibilityEvent::Type;
    using Kind = UiaEventCall::Kind;
    AccessibilityNode region;
    region.role = Role::Group;
    region.name = u"Zapisano";
    region.description = u"Stan zapisu";
    region.live = Live::Polite;
    region.paneTitle = u"Ustawienia";
    const auto calls = [&](Type type, AccessibilityStates changed = {}) {
        AccessibilityEvent e{};
        e.type = type;
        e.changed = changed;
        return uiaEventsFor(e, region);
    };
    const auto one = [](const std::vector<UiaEventCall> &c, Kind kind, int id) {
        return std::count_if(c.begin(), c.end(), [&](const UiaEventCall &x) { return x.kind == kind && x.id == id; })
               == 1;
    };
    CHECK(one(calls(Type::LiveChanged), Kind::Event, UIA_LiveRegionChangedEventId));
    const auto pane = calls(Type::PaneChanged);
    CHECK(pane.size() == 1 && pane[0].kind == Kind::Notification
          && pane[0].value == UiaAttributeValue(std::u16string(u"Ustawienia")));
    CHECK(one(calls(Type::NameChanged), Kind::Property, UIA_NamePropertyId));
    CHECK(one(calls(Type::DescriptionChanged), Kind::Property, UIA_HelpTextPropertyId));
    CHECK(one(calls(Type::RoleChanged), Kind::Property, UIA_ControlTypePropertyId));
    CHECK(one(calls(Type::Focus), Kind::Event, UIA_AutomationFocusChangedEventId));
    AccessibilityStates disabled;
    disabled.disabled = true;
    region.states.disabled = true;
    const auto off = calls(Type::StateChanged, disabled);
    CHECK(off.size() == 1 && off[0].id == UIA_IsEnabledPropertyId && off[0].value == UiaAttributeValue(false));
    CHECK(calls(Type::BoundsChanged).empty());
    // A text input's value: the property and the text's change.
    region.role = Role::TextInput;
    const auto typed = calls(Type::ValueChanged);
    CHECK(one(typed, Kind::Property, UIA_ValueValuePropertyId) && one(typed, Kind::Event, UIA_Text_TextChangedEventId));
}

TEST(expandSelectScrollValues)
{
    AccessibilityStates s;
    s.expandable = true;
    CHECK_EQ(expandCollapseStateOf(s), int(ExpandCollapseState_Collapsed));
    s.expanded = true;
    CHECK_EQ(expandCollapseStateOf(s), int(ExpandCollapseState_Expanded));

    // A pane scrolling down only: 300 px of 1 000 shown, scrolled 350 of its 700.
    AccessibilityNode pane;
    pane.scrolls = pane.scrollY = true;
    pane.scrollContent = {200, 1000};
    pane.scrollViewport = Rect::fromXYWH(0, 0, 200, 300);
    pane.scrollOffset = {0, 350};
    const ScrollAxis down = scrollAxisOf(pane, false);
    CHECK(down.scrollable);
    CHECK(std::abs(down.percent - 50) < 1e-9);
    CHECK(std::abs(down.viewSize - 30) < 1e-9);
    const ScrollAxis across = scrollAxisOf(pane, true);
    CHECK(!across.scrollable);
    CHECK_EQ(across.percent, double(kNoScroll));
    CHECK_EQ(across.viewSize, 100.0);
    // A percent to an offset; NoScroll keeps an axis where it is.
    CHECK(scrollOffsetFor(pane, kNoScroll, 100) == (Point{0, 700}));
    CHECK(scrollOffsetFor(pane, kNoScroll, 0) == (Point{0, 0}));
    CHECK(scrollOffsetFor(pane, 50, kNoScroll) == (Point{0, 350}));
    // Scroll's amounts: a page (the viewport), a tenth of it, nothing.
    CHECK_EQ(scrollStep(ScrollAmount_LargeIncrement, 300), 300.0f);
    CHECK_EQ(scrollStep(ScrollAmount_SmallDecrement, 300), -30.0f);
    CHECK_EQ(scrollStep(ScrollAmount_NoAmount, 300), 0.0f);
}

TEST(toggleStates)
{
    AccessibilityStates s;
    CHECK_EQ(toggleStateOf(s), 0);
    s.checked = true;
    CHECK_EQ(toggleStateOf(s), 1);
    s.mixed = true;
    CHECK_EQ(toggleStateOf(s), 2);
}

TEST(runtimeIds)
{
    using Id = std::array<int, 3>;
    CHECK(runtimeIdOf(5) == (Id{UiaAppendRuntimeId, 5, 0}));
    // The 31st bit and above: the second part.
    CHECK(runtimeIdOf((AccessNodeId(1) << 31) | 5) == (Id{UiaAppendRuntimeId, 5, 1}));
    CHECK(runtimeIdOf(AccessNodeId(1) << 40) == (Id{UiaAppendRuntimeId, 0, 1 << 9}));
    CHECK(runtimeIdOf(~AccessNodeId(0)) == (Id{UiaAppendRuntimeId, 0x7fffffff, 0x7fffffff}));
}

TEST(automationIds)
{
    CHECK_EQ(automationIdOf(0), std::u16string(u"0"));
    CHECK_EQ(automationIdOf(0xa), std::u16string(u"a"));
    CHECK_EQ(automationIdOf(0x1f), std::u16string(u"1f"));
    CHECK_EQ(automationIdOf(0xdeadbeef0123ull), std::u16string(u"deadbeef0123"));
    CHECK_EQ(automationIdOf(~AccessNodeId(0)), std::u16string(u"ffffffffffffffff"));
}

TEST(headingLevels)
{
    AccessibilityNode h;
    h.role = Role::Heading;
    for (int level = 1; level <= 9; ++level) {
        h.level = level;
        CHECK(headingLevelOf(h) == std::optional<long>(80050 + level));
    }
    h.level = 0;
    CHECK(!headingLevelOf(h));
    h.level = 10;
    CHECK(!headingLevelOf(h));
    AccessibilityNode b;
    b.role = Role::Button;
    b.level = 1;
    CHECK(!headingLevelOf(b));
}

TEST(textUnits)
{
    const std::u16string text = u"Ala ma kota.\nZażółć gęślą";
    TextUnits u{text, {0, 13}, {}};
    using V = std::vector<int>;
    CHECK(unitBoundaries(u, TextUnitKind::Document) == (V{0, 25}));
    CHECK(unitBoundaries(u, TextUnitKind::Paragraph) == (V{0, 13, 25}));
    CHECK(unitBoundaries(u, TextUnitKind::Line) == (V{0, 13, 25}));
    // Words: wordAt's pieces, a space run its own.
    CHECK(unitBoundaries(u, TextUnitKind::Word) == (V{0, 3, 4, 6, 7, 11, 12, 13, 19, 20, 25}));
    CHECK_EQ(unitBoundaries(u, TextUnitKind::Character).size(), 26u);
    // A grapheme of two code units (an emoji) is one character.
    const std::u16string emoji = u"a\U0001F600b";
    CHECK(unitBoundaries(TextUnits{emoji, {}, {}}, TextUnitKind::Character) == (V{0, 1, 3, 4}));
    // The unit containing an offset; at the end the last one.
    CHECK(unitAt(u, 5, TextUnitKind::Word) == (Range{4, 6}));
    CHECK(unitAt(u, 15, TextUnitKind::Line) == (Range{13, 25}));
    CHECK(unitAt(u, 25, TextUnitKind::Word) == (Range{20, 25}));
    CHECK(unitAt(u, 0, TextUnitKind::Document) == (Range{0, 25}));
    CHECK(unitAt(TextUnits{u"", {}, {}}, 0, TextUnitKind::Word) == (Range{0, 0}));
    // Moving by units: from the unit's start, clamped, how far it went.
    int moved = 0;
    CHECK_EQ(moveByUnits(u, 5, TextUnitKind::Word, 2, moved), 7);
    CHECK_EQ(moved, 2);
    CHECK_EQ(moveByUnits(u, 5, TextUnitKind::Word, -1, moved), 3);
    CHECK_EQ(moved, -1);
    CHECK_EQ(moveByUnits(u, 5, TextUnitKind::Line, 5, moved), 25);
    CHECK_EQ(moved, 2);
    CHECK_EQ(moveByUnits(u, 2, TextUnitKind::Paragraph, -3, moved), 0);
    CHECK_EQ(moved, 0);
    CHECK_EQ(moveByUnits(u, 14, TextUnitKind::Character, 3, moved), 17);
    CHECK_EQ(moved, 3);
    CHECK_EQ(moveByUnits(u, 3, TextUnitKind::Character, 0, moved), 3);
    CHECK_EQ(moved, 0);
    // From the end: back a word is the last word's start.
    CHECK_EQ(moveByUnits(u, 25, TextUnitKind::Word, -1, moved), 20);
    CHECK_EQ(moved, -1);
    CHECK_EQ(moveByUnits(u, 25, TextUnitKind::Word, 1, moved), 25);
    CHECK_EQ(moved, 0);
    // Format: the runs of one look (textAttributesAt's ranges); none given, the text one run.
    const TextUnits styled{text, {}, {0, 4, 6}};
    CHECK(unitBoundaries(styled, TextUnitKind::Format) == (V{0, 4, 6, 25}));
    CHECK(unitAt(styled, 5, TextUnitKind::Format) == (Range{4, 6}));
    CHECK(unitBoundaries(u, TextUnitKind::Format) == (V{0, 25}));
}

namespace {

TextAttributes runOf(Range range, FontWeight weight, Color color = rgb(0x000000))
{
    TextAttributes a;
    a.range = range;
    a.family = u"Brulion Inter";
    a.fontSize = 16;
    a.weight = weight;
    a.color = color;
    return a;
}

} // namespace

TEST(textAttributeValues)
{
    // What UIA is told of a run: the face's family, the size in points, the weight, italic, the
    // colour as a COLORREF, underline and strike-through as line styles.
    TextAttributes a = runOf({0, 4}, FontWeight{FontWeight::Bold}, rgb(0x2c6aa3));
    a.style = FontStyle::Italic;
    a.underline = true;
    using V = UiaAttributeValue;
    CHECK(uiaAttribute(a, UIA_FontNameAttributeId) == V(std::u16string(u"Brulion Inter")));
    CHECK(uiaAttribute(a, UIA_FontSizeAttributeId) == V(12.0)); // 16 px at 96 dpi
    CHECK(uiaAttribute(a, UIA_FontWeightAttributeId) == V(700L));
    CHECK(uiaAttribute(a, UIA_IsItalicAttributeId) == V(true));
    CHECK(uiaAttribute(a, UIA_ForegroundColorAttributeId) == V(long(0xa36a2c))); // 0x00BBGGRR
    CHECK(uiaAttribute(a, UIA_UnderlineStyleAttributeId) == V(1L));              // TextDecorationLineStyle_Single
    CHECK(uiaAttribute(a, UIA_StrikethroughStyleAttributeId) == V(0L));          // TextDecorationLineStyle_None
    CHECK(!uiaAttribute(a, UIA_BackgroundColorAttributeId));                     // (not reported)
}

TEST(textAttributesOverARange)
{
    // "Ala " regular, "ma" bold, " kota" regular.
    const std::vector<TextAttributes> runs{runOf({0, 4}, {}), runOf({4, 6}, FontWeight{FontWeight::Bold}),
                                           runOf({6, 11}, {})};
    const auto weightOver = [&](Range r) { return attributeOver(runs, r, UIA_FontWeightAttributeId); };
    CHECK(weightOver({0, 4}).value == UiaAttributeValue(400L));
    CHECK(weightOver({3, 5}).mixed);
    CHECK(weightOver({4, 4}).value == UiaAttributeValue(700L));   // degenerate: the run at it
    CHECK(weightOver({11, 11}).value == UiaAttributeValue(400L)); // the end: the last run's
    CHECK(attributeOver(runs, {0, 11}, UIA_FontNameAttributeId).value
          == UiaAttributeValue(std::u16string(u"Brulion Inter")));
    const RangeAttribute none = attributeOver(runs, {0, 11}, UIA_BackgroundColorAttributeId);
    CHECK(!none.value && !none.mixed);
    CHECK(!attributeOver({}, {0, 0}, UIA_FontWeightAttributeId).value); // no laid-out text

    // Searching: the first run of a value in the range (the last when backward), cut to the range.
    const UiaAttributeValue bold(700L), regular(400L);
    CHECK(findAttribute(runs, {0, 11}, UIA_FontWeightAttributeId, bold, false) == (Range{4, 6}));
    CHECK(findAttribute(runs, {0, 11}, UIA_FontWeightAttributeId, regular, true) == (Range{6, 11}));
    CHECK(findAttribute(runs, {2, 9}, UIA_FontWeightAttributeId, regular, false) == (Range{2, 4}));
    CHECK(!findAttribute(runs, {0, 4}, UIA_FontWeightAttributeId, bold, false));
    CHECK(!findAttribute(runs, {0, 11}, UIA_BackgroundColorAttributeId, bold, false));
}

TEST(boundsOnTheScreen)
{
    const Rect r = screenBounds(Rect::fromXYWH(10, 20, 30, 40), 1.5f, {100, 200});
    CHECK_EQ(r.origin.x, 115.0f);
    CHECK_EQ(r.origin.y, 230.0f);
    CHECK_EQ(r.size.width, 45.0f);
    CHECK_EQ(r.size.height, 60.0f);
}

// --- the input method (IMM32's messages into the focused element) --------------------------------

namespace {

std::shared_ptr<FontCollection> loadFonts();

// A text field on the test platform, focused: the element an input method types into.
struct Field {
    Entity<TextInput> input;
    explicit Field(Context<Field> &cx)
        : input(cx.newEntity<TextInput>(TextInputOptions{u"Pole", false, InputHandler::Purpose::Text, {}, {}}))
    { }
    AnyElement render(Window &, Context<Field> &) { return div().sizeFull().p(10).textSize(16).child(input); }
};

struct FieldOnTestPlatform {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({300, 100});
    Entity<Field> field = app.newEntity<Field>();
    FieldOnTestPlatform()
    {
        app.openWindow(tw, field);
        tw.settle();
        tw.simulateClick({20, 20});
    }
    InputHandler &handler() { return *tw.callbacks().inputHandler(); }
    const TextInput &input() { return field.read(app).input.read(app); }
    std::u16string text() { return input().text(); }
};

} // namespace

TEST(compositionMarkedThenCommitted)
{
    FieldOnTestPlatform f;
    f.tw.simulateCommit(u"Ala ");
    // Pinyin, a Japanese IME, a Polish one with dead keys: the text composed is marked…
    applyComposition(f.handler(), {std::nullopt, u"zaz", -1});
    CHECK_EQ(f.text(), std::u16string(u"Ala zaz"));
    CHECK(f.handler().markedRange() == std::optional<Range>(Range{4, 7}));
    applyComposition(f.handler(), {std::nullopt, u"zażó", 2});
    CHECK_EQ(f.text(), std::u16string(u"Ala zażó"));
    CHECK(f.handler().markedRange() == std::optional<Range>(Range{4, 8}));
    CHECK(f.handler().selection() == std::optional<InputHandler::Selection>(InputHandler::Selection{6, 6}));
    // …and its result replaces it.
    applyComposition(f.handler(), {u"zażółć", std::nullopt, -1});
    CHECK_EQ(f.text(), std::u16string(u"Ala zażółć"));
    CHECK(!f.handler().markedRange());
    CHECK(f.handler().selection() == std::optional<InputHandler::Selection>(InputHandler::Selection{10, 10}));
    endComposition(f.handler());
    CHECK_EQ(f.text(), std::u16string(u"Ala zażółć"));
}

TEST(compositionTargetClause)
{
    // A Japanese IME converting "kanjihenkan": "漢字変換" composed, its first clause the one being
    // converted (GCS_COMPATTR: ATTR_TARGET_CONVERTED) — selected within the marked text, as
    // macOS's and IBus's clauses are, so the field shows which part the candidates are for.
    using A = std::vector<std::uint8_t>;
    CHECK(targetClause(A{ATTR_TARGET_CONVERTED, ATTR_TARGET_CONVERTED, ATTR_CONVERTED, ATTR_CONVERTED})
          == std::optional<Range>(Range{0, 2}));
    CHECK(targetClause(A{ATTR_INPUT, ATTR_INPUT, ATTR_TARGET_NOTCONVERTED, ATTR_TARGET_NOTCONVERTED})
          == std::optional<Range>(Range{2, 4}));
    CHECK(!targetClause(A{ATTR_INPUT, ATTR_INPUT, ATTR_INPUT}));
    CHECK(!targetClause(A{}));
    FieldOnTestPlatform f;
    f.tw.simulateCommit(u"Ala ");
    applyComposition(f.handler(), {std::nullopt, u"漢字変換", 4, Range{0, 2}});
    CHECK(f.handler().markedRange() == std::optional<Range>(Range{4, 8}));
    CHECK(f.handler().selection() == std::optional<InputHandler::Selection>(InputHandler::Selection{4, 6}));
    // The next clause: the selection follows it; a clause past the text is clamped.
    applyComposition(f.handler(), {std::nullopt, u"漢字変換", 4, Range{2, 9}});
    CHECK(f.handler().selection() == std::optional<InputHandler::Selection>(InputHandler::Selection{6, 8}));
}

TEST(compositionResultAndANewOne)
{
    // One message may commit a phrase and start the next.
    FieldOnTestPlatform f;
    applyComposition(f.handler(), {std::nullopt, u"ni", -1});
    applyComposition(f.handler(), {u"你", u"h", -1});
    CHECK_EQ(f.text(), std::u16string(u"你h"));
    CHECK(f.handler().markedRange() == std::optional<Range>(Range{1, 2}));
}

TEST(compositionCancelled)
{
    FieldOnTestPlatform f;
    f.tw.simulateCommit(u"x");
    applyComposition(f.handler(), {std::nullopt, u"kan", -1});
    // Escape: the composition emptied, then ended.
    applyComposition(f.handler(), {std::nullopt, u"", -1});
    CHECK_EQ(f.text(), std::u16string(u"x"));
    CHECK(!f.handler().markedRange());
    applyComposition(f.handler(), {std::nullopt, u"kan", -1});
    endComposition(f.handler()); // (ended with no result: gone)
    CHECK_EQ(f.text(), std::u16string(u"x"));
    CHECK(!f.handler().markedRange());
}

TEST(candidateWindowUnderTheText)
{
    FieldOnTestPlatform f;
    f.tw.simulateCommit(u"Ala ");
    const auto caret = candidateRect(f.handler(), 1);
    CHECK(caret.has_value());
    applyComposition(f.handler(), {std::nullopt, u"kot", -1});
    const auto marked = candidateRect(f.handler(), 1);
    const auto doubled = candidateRect(f.handler(), 2);
    CHECK(marked && doubled);
    if (caret && marked && doubled) {
        // Composing: at the marked text's start — where the caret was before it.
        CHECK(std::abs(marked->origin.x - caret->origin.x) < 0.5f);
        CHECK(marked->size.height > 0);
        CHECK(std::abs(doubled->origin.x - 2 * marked->origin.x) < 0.5f);
        CHECK(std::abs(doubled->size.height - 2 * marked->size.height) < 0.5f);
    }
}

// --- TSF: the text store over the field's handler -------------------------------------------------

TEST(tsfCompositionMarkedThenUnmarked)
{
    FieldOnTestPlatform f;
    f.tw.simulateCommit(u"Ala kot");
    f.handler().setSelection({4, 4});
    markComposition(f.handler(), Range{4, 7});
    CHECK(f.handler().markedRange() == std::optional<Range>(Range{4, 7}));
    CHECK_EQ(f.text(), std::u16string(u"Ala kot"));
    CHECK(f.handler().selection() == std::optional<InputHandler::Selection>(InputHandler::Selection{4, 4}));
    unmarkComposition(f.handler());
    CHECK(!f.handler().markedRange());
    CHECK_EQ(f.text(), std::u16string(u"Ala kot"));
    // Beyond the text: clamped.
    markComposition(f.handler(), Range{5, 99});
    CHECK(f.handler().markedRange() == std::optional<Range>(Range{5, 7}));
}

namespace {

// TSF's side of a text store: its sink, which is granted the locks and told the changes. (On the
// stack, never deleted through its interface: GCC's warning of COM's non-virtual destructor does
// not apply.)
#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wnon-virtual-dtor"
#endif
struct FakeSink final : ITextStoreACPSink {
    ITextStoreACP *store = nullptr;
    std::function<void(ITextStoreACP *)> whenLocked;
    int textChanges = 0, selectionChanges = 0, layoutChanges = 0;
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID iid, void **out) override
    {
        if (iid == IID_IUnknown || iid == IID_ITextStoreACPSink) {
            *out = this;
            return S_OK;
        }
        *out = nullptr;
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return 2; }
    ULONG STDMETHODCALLTYPE Release() override { return 1; }
    HRESULT STDMETHODCALLTYPE OnTextChange(DWORD, const TS_TEXTCHANGE *) override
    {
        ++textChanges;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnSelectionChange() override
    {
        ++selectionChanges;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnLayoutChange(TsLayoutCode, TsViewCookie) override
    {
        ++layoutChanges;
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnStatusChange(DWORD) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnAttrsChange(LONG, LONG, ULONG, const TS_ATTRID *) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnLockGranted(DWORD) override
    {
        if (whenLocked)
            whenLocked(store);
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnStartEditTransaction() override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnEndEditTransaction() override { return S_OK; }
};
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

std::u16string storeText(ITextStoreACP *store, LONG start, LONG end)
{
    std::u16string text(std::size_t(end - start) + 1, u'\0');
    ULONG got = 0, runs = 0;
    TS_RUNINFO run[4];
    LONG next = 0;
    store->GetText(start, end, reinterpret_cast<WCHAR *>(text.data()), ULONG(text.size()), &got, run, 4, &runs, &next);
    text.resize(got);
    return text;
}

} // namespace

TEST(tsfTextStoreReadsAndEdits)
{
    FieldOnTestPlatform f;
    f.tw.simulateCommit(u"Zażółć ");
    TsfHost host;
    host.handler = [&f] { return &f.handler(); };
    host.toScreen = [](Rect r) { return RECT{LONG(r.left()), LONG(r.top()), LONG(r.right()), LONG(r.bottom())}; };
    ITextStoreACP *store = makeTextStore(host);
    FakeSink sink;
    sink.store = store;
    CHECK_EQ(store->AdviseSink(IID_ITextStoreACPSink, &sink, TS_AS_ALL_SINKS), S_OK);
    // Nothing without a lock.
    LONG end = -1;
    CHECK_EQ(store->GetEndACP(&end), HRESULT(TS_E_NOLOCK));

    std::u16string read;
    TS_SELECTION_ACP selection{};
    ULONG fetched = 0;
    RECT caret{};
    BOOL clipped = TRUE;
    sink.whenLocked = [&](ITextStoreACP *s) {
        s->GetEndACP(&end);
        read = storeText(s, 0, end);
        s->GetSelection(TS_DEFAULT_SELECTION, 1, &selection, &fetched);
        s->GetTextExt(0, selection.acpStart, selection.acpEnd, &caret, &clipped);
        // An input method types at the caret, then selects a word.
        const std::u16string typed = u"jaźń";
        LONG insStart = 0, insEnd = 0;
        TS_TEXTCHANGE change{};
        s->InsertTextAtSelection(0, reinterpret_cast<const WCHAR *>(typed.data()), ULONG(typed.size()), &insStart,
                                 &insEnd, &change);
        TS_SELECTION_ACP word{0, 6, {TS_AE_END, FALSE}};
        s->SetSelection(1, &word);
    };
    HRESULT session = E_FAIL;
    CHECK_EQ(store->RequestLock(TS_LF_READWRITE | TS_LF_SYNC, &session), S_OK);
    CHECK_EQ(session, S_OK);
    CHECK_EQ(end, 7L);
    CHECK_EQ(read, std::u16string(u"Zażółć "));
    CHECK_EQ(fetched, 1ul);
    CHECK_EQ(selection.acpStart, 7L);
    CHECK_EQ(selection.acpEnd, 7L);
    CHECK(caret.bottom > caret.top);
    CHECK_EQ(f.text(), std::u16string(u"Zażółć jaźń"));
    CHECK(f.handler().selection() == std::optional<InputHandler::Selection>(InputHandler::Selection{0, 6}));
    // TSF's own edits are not told back to it.
    CHECK_EQ(sink.textChanges, 0);
    // The app's are, outside a lock.
    f.tw.simulateCommit(u"!");
    textStoreChanged(store);
    CHECK_EQ(sink.textChanges, 1);
    CHECK_EQ(sink.selectionChanges, 1);
    CHECK_EQ(sink.layoutChanges, 1);
    // A read lock cannot write.
    sink.whenLocked = [&](ITextStoreACP *s) {
        const std::u16string typed = u"x";
        LONG a = 0, b = 0;
        TS_TEXTCHANGE change{};
        CHECK_EQ(s->InsertTextAtSelection(0, reinterpret_cast<const WCHAR *>(typed.data()), 1, &a, &b, &change),
                 HRESULT(TS_E_NOLOCK));
    };
    CHECK_EQ(store->RequestLock(TS_LF_READ | TS_LF_SYNC, &session), S_OK);
    CHECK_EQ(store->UnadviseSink(&sink), S_OK);
    store->Release();
}

// --- a window -----------------------------------------------------------------------------------

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

// A still picture: a band and a line of Polish text (no caret, nothing that moves).
struct Sample {
    AnyElement render(Window &, Context<Sample> &)
    {
        return div()
                .sizeFull()
                .flexCol()
                .gap(6)
                .p(8)
                .bg(rgb(0xf4efe6))
                .textSize(16)
                .textColor(rgb(0x202020))
                .child(div().w(120).h(24).rounded(6).bg(rgb(0xff8000)))
                .child(text(u"Zażółć gęślą jaźń"));
    }
};

// A band that counts its clicks above a text field.
struct Probe {
    int clicks = 0;
    int lastCount = 0;
    PointerKind lastPointer = PointerKind::Mouse;
    Entity<TextInput> field;
    explicit Probe(Context<Probe> &cx)
        : field(cx.newEntity<TextInput>(TextInputOptions{u"Pole", false, InputHandler::Purpose::Text, {}, {}}))
    { }
    AnyElement render(Window &, Context<Probe> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .gap(10)
                .p(10)
                .bg(rgb(0x2060c0))
                .textSize(16)
                .child(div().id(u"band")
                               .w(100)
                               .h(40)
                               .bg(rgb(0xff8000))
                               .onClick(cx.listener([](Probe &p, const ClickEvent &e, Window &, Context<Probe> &pcx) {
                                   ++p.clicks;
                                   p.lastCount = e.clickCount();
                                   p.lastPointer = e.up.pointer;
                                   pcx.notify();
                               })))
                .child(div().w(200).bg(rgb(0xffffff)).child(field));
    }
};

// A Win32 window showing a view (`View`), with its App; skipped where no window can be made.
template<typename View>
struct LiveWindow {
    std::shared_ptr<Win32Platform> platform{Win32Platform::create()};
    std::unique_ptr<PlatformWindow> host;
    std::unique_ptr<App> app;
    Entity<View> view;
    Window *window = nullptr;
    HWND hwnd = nullptr;

    explicit LiveWindow(Size size)
    {
        if (!platform)
            SKIP("no window class");
        host = platform->openWindow({u"tst_atrament_win32", size});
        hwnd = static_cast<HWND>(Win32Platform::handleOf(*host));
        if (!hwnd)
            SKIP("no window (no desktop)");
        app = std::make_unique<App>(platform, loadFonts());
        view = app->newEntity<View>();
        window = &app->openWindow(*host, view);
        CHECK(waitFor([this] { return platform->framesPresented() >= 1; }));
    }
    ~LiveWindow() { app.reset(); }
    bool waitFor(const std::function<bool()> &done, std::chrono::milliseconds most = 10s)
    {
        return platform->runUntil(done, most);
    }
    // The window's client area in device px.
    Size client() const
    {
        RECT r;
        GetClientRect(hwnd, &r);
        return {float(r.right), float(r.bottom)};
    }
    // Posts a press and a release of the left button at a logical point.
    void click(Point p)
    {
        const float s = host->scaleFactor();
        const LPARAM at = MAKELPARAM(int(std::lround(p.x * s)), int(std::lround(p.y * s)));
        PostMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, at);
        PostMessageW(hwnd, WM_LBUTTONUP, 0, at);
    }
};

struct Shot {
    int width = 0;
    int height = 0;
    std::vector<Pixel> pixels; // opaque RGBA, row by row
    Pixel at(int x, int y) const { return pixels[std::size_t(y) * std::size_t(width) + std::size_t(x)]; }
};

// What the window shows, as PrintWindow paints it (its client area).
Shot grab(HWND hwnd, bool composed = false)
{
    RECT r;
    GetClientRect(hwnd, &r);
    Shot p{int(r.right), int(r.bottom), {}};
    BITMAPINFO info{};
    info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth = p.width;
    info.bmiHeader.biHeight = -p.height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    void *bits = nullptr;
    HDC screen = GetDC(nullptr);
    HDC dc = CreateCompatibleDC(screen);
    HBITMAP bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &bits, nullptr, 0);
    HGDIOBJ old = SelectObject(dc, bitmap);
    // (`composed`: PW_RENDERFULLCONTENT, what DWM composed — a swap chain's frame, the GPU
    // renderer's; it may lag a resize, so the DIB's windows are asked to paint themselves.)
    PrintWindow(hwnd, dc, PW_CLIENTONLY | (composed ? 2 /* PW_RENDERFULLCONTENT */ : 0));
    GdiFlush();
    const auto *words = static_cast<const std::uint32_t *>(bits);
    for (int i = 0; i < p.width * p.height; ++i) {
        const std::uint32_t w = words[i];
        p.pixels.push_back(Pixel{std::uint8_t(w >> 16), std::uint8_t(w >> 8), std::uint8_t(w), 0xff});
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(nullptr, screen);
    return p;
}

Shot pictureOf(const RasterTarget &t)
{
    Shot p{t.width, t.height, {}};
    for (const Pixel &px : t.pixels)
        p.pixels.push_back(Pixel{px.r, px.g, px.b, 0xff}); // (opaque: drawn over white)
    return p;
}

// Binary PPM (P6): the golden images of this test, readable without a library.
std::optional<Shot> readPpm(const std::string &path)
{
    std::ifstream in(path, std::ios::binary);
    std::string magic;
    int w = 0, h = 0, most = 0;
    if (!(in >> magic >> w >> h >> most) || magic != "P6" || most != 255)
        return std::nullopt;
    in.get();
    Shot p{w, h, {}};
    std::vector<char> bytes(std::size_t(w) * std::size_t(h) * 3);
    if (!in.read(bytes.data(), std::streamsize(bytes.size())))
        return std::nullopt;
    for (std::size_t i = 0; i < bytes.size(); i += 3)
        p.pixels.push_back(Pixel{std::uint8_t(bytes[i]), std::uint8_t(bytes[i + 1]), std::uint8_t(bytes[i + 2]), 0xff});
    return p;
}

void writePpm(const std::string &path, const Shot &p)
{
    std::ofstream out(path, std::ios::binary);
    out << "P6\n" << p.width << ' ' << p.height << "\n255\n";
    for (const Pixel &px : p.pixels)
        out << char(px.r) << char(px.g) << char(px.b);
}

// The largest difference of a channel (and the pictures' sizes equal).
int difference(const Shot &a, const Shot &b)
{
    if (a.width != b.width || a.height != b.height)
        return 256;
    int most = 0;
    for (std::size_t i = 0; i < a.pixels.size(); ++i) {
        const Pixel p = a.pixels[i], q = b.pixels[i];
        most = std::max({most, std::abs(p.r - q.r), std::abs(p.g - q.g), std::abs(p.b - q.b)});
    }
    return most;
}

// The same view on the test platform, at the same size and scale: the CPU renderer's own frame.
template<typename View>
Shot drawnByCpu(Size size, float scale)
{
    auto test = std::make_shared<TestPlatform>();
    App app(test, loadFonts());
    TestWindow &tw = test->newWindow(size, scale);
    app.openWindow(tw, app.newEntity<View>());
    tw.settle();
    return pictureOf(tw.image());
}

// The DLLs a program imports (its PE import table), lower-case.
std::vector<std::string> importsOf(const std::string &bytes)
{
    std::vector<std::string> dlls;
    const auto at = [&bytes](std::size_t offset) { return bytes.data() + offset; };
    if (bytes.size() < sizeof(IMAGE_DOS_HEADER))
        return dlls;
    IMAGE_DOS_HEADER dos;
    std::memcpy(&dos, at(0), sizeof dos);
    IMAGE_NT_HEADERS64 nt;
    if (std::size_t(dos.e_lfanew) + sizeof nt > bytes.size())
        return dlls;
    std::memcpy(&nt, at(std::size_t(dos.e_lfanew)), sizeof nt);
    const std::size_t sections = std::size_t(dos.e_lfanew) + offsetof(IMAGE_NT_HEADERS64, OptionalHeader)
                                 + nt.FileHeader.SizeOfOptionalHeader;
    const auto fileOffset = [&](DWORD rva) -> std::size_t {
        for (int i = 0; i < nt.FileHeader.NumberOfSections; ++i) {
            IMAGE_SECTION_HEADER h;
            std::memcpy(&h, at(sections + std::size_t(i) * sizeof h), sizeof h);
            if (rva >= h.VirtualAddress && rva < h.VirtualAddress + h.SizeOfRawData)
                return rva - h.VirtualAddress + h.PointerToRawData;
        }
        return 0;
    };
    std::size_t d = fileOffset(nt.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT].VirtualAddress);
    for (; d && d + sizeof(IMAGE_IMPORT_DESCRIPTOR) <= bytes.size(); d += sizeof(IMAGE_IMPORT_DESCRIPTOR)) {
        IMAGE_IMPORT_DESCRIPTOR import;
        std::memcpy(&import, at(d), sizeof import);
        if (!import.Name)
            break;
        std::string name(at(fileOffset(import.Name)));
        for (char &c : name)
            c = char(std::tolower(static_cast<unsigned char>(c)));
        dlls.push_back(name);
    }
    return dlls;
}

void keepPicture(const char *name, const Shot &p)
{
    if (const char *dir = std::getenv("BRULION_ATRAMENT_WIN32_OUT"); dir && *dir)
        writePpm(std::string(dir) + "/" + name + ".ppm", p);
}

} // namespace

TEST(frameOnTheScreen)
{
    LiveWindow<Sample> live({240, 80});
    const float scale = live.host->scaleFactor();
    CHECK_EQ(scale, float(GetDpiForWindow(live.hwnd)) / 96);
    const Size client = live.client();
    CHECK_EQ(live.host->contentSize().width, client.width / scale);
    CHECK_EQ(live.host->contentSize().height, client.height / scale);
    const Shot shown = grab(live.hwnd);
    const Shot cpu = drawnByCpu<Sample>(live.host->contentSize(), scale);
    keepPicture("frameOnTheScreen", shown);
    // What is on the screen is the frame the CPU renderer drew.
    CHECK_EQ(difference(shown, cpu), 0);
    CHECK_EQ(shown.at(20, 20).r, 0xff); // (the band)
    // And that frame is the golden image (at 96 dpi: the CI runner's, Wine's).
    if (scale != 1)
        return;
    const std::string golden = BRULION_SOURCE_DIR "/tests/atrament/win32/goldens/sample.ppm";
    if (const char *update = std::getenv("BRULION_ATRAMENT_UPDATE_GOLDENS"); update && *update == '1')
        writePpm(golden, cpu);
    const auto expected = readPpm(golden);
    CHECK(expected.has_value());
    if (expected)
        CHECK(difference(cpu, *expected) <= 2);
}

TEST(gpuFrameAsTheCpus)
{
    // BRULION_ATRAMENT_RENDERER=gpu: with the GPU renderer built in and an adapter (D3D12's WARP on a
    // runner without a GPU), the frame on the screen is the GPU's, within 2 levels of the CPU
    // renderer's; without either, the window still shows the CPU renderer's frame.
    struct Asked {
        Asked() { _putenv_s("BRULION_ATRAMENT_RENDERER", "gpu"); }
        ~Asked() { _putenv_s("BRULION_ATRAMENT_RENDERER", ""); }
    } asked;
    LiveWindow<Sample> live({240, 80});
    live.waitFor([] { return false; }, 200ms);
    const int onTheGpu = Win32Platform::gpuFramesPresented(*live.host);
    std::printf("      GPU renderer %s, %d frame(s) on the GPU\n", GpuPresenter::requested() ? "built in" : "not built",
                onTheGpu);
    const char *required = std::getenv("BRULION_ATRAMENT_WIN32_REQUIRE_GPU");
    if (required && *required == '1')
        CHECK(onTheGpu > 0);
    const Shot shown = grab(live.hwnd, onTheGpu > 0);
    keepPicture(onTheGpu > 0 ? "gpuFrame" : "gpuAskedCpuFrame", shown);
    CHECK(difference(shown, drawnByCpu<Sample>(live.host->contentSize(), live.host->scaleFactor())) <= 2);
}

TEST(resized)
{
    LiveWindow<Sample> live({240, 80});
    const float scale = live.host->scaleFactor();
    const UINT dpi = GetDpiForWindow(live.hwnd);
    RECT r{0, 0, LONG(std::lround(300 * scale)), LONG(std::lround(100 * scale))};
    AdjustWindowRectExForDpi(&r, WS_OVERLAPPEDWINDOW, FALSE, 0, dpi);
    const int before = live.platform->framesPresented();
    SetWindowPos(live.hwnd, nullptr, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER);
    CHECK(live.waitFor([&] { return live.platform->framesPresented() > before; }));
    CHECK_EQ(live.host->contentSize().width, 300.0f);
    CHECK_EQ(live.host->contentSize().height, 100.0f);
    const Shot shown = grab(live.hwnd);
    CHECK_EQ(shown.width, int(std::lround(300 * scale)));
    CHECK_EQ(difference(shown, drawnByCpu<Sample>({300, 100}, scale)), 0);
}

TEST(movedToAMonitorOfAnotherScale)
{
    // Per-monitor DPI (V2): Windows tells WM_DPICHANGED and the rectangle the window should take;
    // the window takes it and draws at the new scale. (Sent here by hand, the window's frame keeps
    // its old metrics: the logical size is only nearly the same, so it is not checked.)
    LiveWindow<Sample> live({240, 80});
    const float before = live.host->scaleFactor();
    const UINT dpi = UINT(std::lround(before * 96 * 1.5f));
    const float scale = float(dpi) / 96;
    RECT r{0, 0, LONG(std::lround(240 * scale)), LONG(std::lround(80 * scale))};
    AdjustWindowRectExForDpi(&r, WS_OVERLAPPEDWINDOW, FALSE, 0, dpi);
    RECT window;
    GetWindowRect(live.hwnd, &window);
    RECT suggested{window.left, window.top, window.left + r.right - r.left, window.top + r.bottom - r.top};
    const int frames = live.platform->framesPresented();
    SendMessageW(live.hwnd, WM_DPICHANGED, MAKEWPARAM(dpi, dpi), reinterpret_cast<LPARAM>(&suggested));
    CHECK_EQ(live.host->scaleFactor(), scale);
    CHECK(live.waitFor([&] { return live.platform->framesPresented() > frames; }));
    const Size client = live.client();
    CHECK_EQ(live.host->contentSize().width, client.width / scale);
    CHECK_EQ(live.host->contentSize().height, client.height / scale);
    const Shot shown = grab(live.hwnd);
    keepPicture("movedToAMonitorOfAnotherScale", shown);
    CHECK_EQ(difference(shown, drawnByCpu<Sample>(live.host->contentSize(), scale)), 0);
}

TEST(clicksThroughMessages)
{
    LiveWindow<Probe> live({300, 160});
    const auto probe = [&] { return live.view.read(*live.app); };
    live.click({50, 30});
    CHECK(live.waitFor([&] { return probe().clicks == 1; }));
    CHECK_EQ(probe().lastCount, 1);
    // Again at once: a double click.
    live.click({51, 31});
    CHECK(live.waitFor([&] { return probe().clicks == 2; }));
    CHECK_EQ(probe().lastCount, 2);
    // Outside the band: not its click.
    live.click({250, 30});
    live.waitFor([] { return false; }, 200ms);
    CHECK_EQ(probe().clicks, 2);
}

TEST(touchThroughPointerInput)
{
    // A finger's tap as Windows gives it (WM_POINTER from injected touch input): a click by a
    // finger, and no second one from the mouse messages Windows makes of it.
    LiveWindow<Probe> live({300, 160});
    using Create = HSYNTHETICPOINTERDEVICE(WINAPI *)(POINTER_INPUT_TYPE, ULONG, POINTER_FEEDBACK_MODE);
    using Inject = BOOL(WINAPI *)(HSYNTHETICPOINTERDEVICE, const POINTER_TYPE_INFO *, UINT32);
    using Destroy = void(WINAPI *)(HSYNTHETICPOINTERDEVICE);
    HMODULE user = GetModuleHandleW(L"user32.dll");
    const auto create =
            reinterpret_cast<Create>(reinterpret_cast<void *>(GetProcAddress(user, "CreateSyntheticPointerDevice")));
    const auto inject =
            reinterpret_cast<Inject>(reinterpret_cast<void *>(GetProcAddress(user, "InjectSyntheticPointerInput")));
    const auto destroy =
            reinterpret_cast<Destroy>(reinterpret_cast<void *>(GetProcAddress(user, "DestroySyntheticPointerDevice")));
    HSYNTHETICPOINTERDEVICE device = create ? create(PT_TOUCH, 1, POINTER_FEEDBACK_NONE) : nullptr;
    if (!device || !inject)
        SKIP("no synthetic pointer input (Windows 10 1809+; not in Wine)");
    SetForegroundWindow(live.hwnd);
    live.waitFor([] { return false; }, 200ms);
    const float s = live.host->scaleFactor();
    POINT at{LONG(std::lround(50 * s)), LONG(std::lround(30 * s))}; // (the band)
    ClientToScreen(live.hwnd, &at);
    const auto touch = [&](POINTER_FLAGS flags) {
        POINTER_TYPE_INFO info{};
        info.type = PT_TOUCH;
        POINTER_TOUCH_INFO &t = info.touchInfo;
        t.pointerInfo.pointerType = PT_TOUCH;
        t.pointerInfo.pointerId = 0;
        t.pointerInfo.ptPixelLocation = at;
        t.pointerInfo.pointerFlags = flags;
        t.touchMask = TOUCH_MASK_CONTACTAREA;
        t.rcContact = {at.x - 2, at.y - 2, at.x + 2, at.y + 2};
        return inject(device, &info, 1);
    };
    const bool injected = touch(POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT);
    live.waitFor([] { return false; }, 50ms);
    touch(POINTER_FLAG_UP);
    if (destroy)
        destroy(device);
    if (!injected)
        SKIP("touch input not injected (no interactive desktop)");
    const auto probe = [&] { return live.view.read(*live.app); };
    CHECK(live.waitFor([&] { return probe().clicks >= 1; }, 5s));
    live.waitFor([] { return false; }, 300ms);
    CHECK_EQ(probe().clicks, 1);
    CHECK(probe().lastPointer == PointerKind::Touch);
}

TEST(typingThroughMessages)
{
    LiveWindow<Probe> live({300, 160});
    const auto text = [&] { return live.view.read(*live.app).field.read(*live.app).text(); };
    live.click({30, 70}); // (the field: under the band)
    live.waitFor([] { return false; }, 100ms);
    // Characters as an input method or another program sends them (WM_CHAR alone), an emoji as
    // its two UTF-16 units.
    for (const char16_t c : std::u16string(u"ąż\U0001F600"))
        PostMessageW(live.hwnd, WM_CHAR, WPARAM(c), 1);
    CHECK(live.waitFor([&] { return text() == u"ąż\U0001F600"; }));
    CHECK_EQ(text(), std::u16string(u"ąż\U0001F600"));
    // A key press: Backspace (its WM_CHAR, made by TranslateMessage, is the key's: not typed).
    PostMessageW(live.hwnd, WM_KEYDOWN, VK_BACK, 1);
    PostMessageW(live.hwnd, WM_KEYUP, VK_BACK, LPARAM(0xC0000001));
    CHECK(live.waitFor([&] { return text() == u"ąż"; }));
    CHECK_EQ(text(), std::u16string(u"ąż"));
}

TEST(inputMethodThroughTheWindow)
{
    // IMM32 as an input method drives it: a composition set on the window's context, then
    // completed (Windows' and Wine's IMM answer ImmSetCompositionString with the messages).
    LiveWindow<Probe> live({300, 160});
    const auto field = [&]() -> const TextInput & { return live.view.read(*live.app).field.read(*live.app); };
    live.click({30, 70});
    live.waitFor([] { return false; }, 100ms);
    HIMC context = ImmGetContext(live.hwnd);
    if (!context)
        SKIP("no input method context");
    ImmSetOpenStatus(context, TRUE);
    const std::u16string composing = u"zaż";
    ImmSetCompositionStringW(context, SCS_SETSTR, const_cast<char16_t *>(composing.data()),
                             DWORD(composing.size() * sizeof(char16_t)), nullptr, 0);
    if (!live.waitFor([&] { return field().text() == composing; }, 2s)) {
        ImmReleaseContext(live.hwnd, context);
        SKIP("the input method context answered no ImmSetCompositionString");
    }
    CHECK(field().markedRange() == std::optional<Range>(Range{0, 3}));
    ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
    CHECK(live.waitFor([&] { return !field().markedRange(); }, 2s));
    CHECK_EQ(field().text(), composing);
    ImmReleaseContext(live.hwnd, context);
}

namespace {

// A form for a screen reader: a button, a checkbox, a field.
struct Form {
    int saved = 0;
    bool done = false;
    float volume = 30;
    Entity<TextInput> field;
    Entity<TextInput> shown;
    explicit Form(Context<Form> &cx)
        : field(cx.newEntity<TextInput>(TextInputOptions{u"Tytuł", false, InputHandler::Purpose::Text, {}, u"Tytuł"}))
        , shown(cx.newEntity<TextInput>([] {
            TextInputOptions o{u"", false, InputHandler::Purpose::Text, u"tylko do odczytu", u"Ścieżka"};
            o.readOnly = true;
            return o;
        }()))
    { }
    AnyElement render(Window &, Context<Form> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .gap(8)
                .p(10)
                .bg(rgb(0xffffff))
                .textSize(16)
                .fontFamily(u"Brulion Inter")
                .child(div().id(u"title").role(Role::Heading).ariaLevel(2).child(text(u"Formularz")))
                .child(div().id(u"save")
                               .p(4)
                               .bg(rgb(0xdddddd))
                               .child(text(u"Zapisz"))
                               .onClick(cx.listener([](Form &f, const ClickEvent &, Window &, Context<Form> &fcx) {
                                   ++f.saved;
                                   fcx.notify();
                               })))
                .child(div().id(u"done")
                               .p(4)
                               .checked(done)
                               .child(text(u"Gotowe"))
                               .onClick(cx.listener([](Form &f, const ClickEvent &, Window &, Context<Form> &fcx) {
                                   f.done = !f.done;
                                   fcx.notify();
                               })))
                .child(div().w(200).child(field))
                .child(div().w(200).child(shown))
                .child(slider(u"volume", volume, 0, 100, 5, u"Głośność",
                              cx.listener([](Form &f, float value, Window &, Context<Form> &fcx) {
                                  f.volume = value;
                                  fcx.notify();
                              })));
    }
};

// What a UI Automation client sees of a window and does in it — on a thread of its own, as a
// screen reader is a process of its own: the window's thread answers it from its loop.
struct UiaClient {
    std::vector<std::string> seen; // "<control type> <name>"
    bool invoked = false, toggled = false, valueSet = false, available = true;
    bool noPatterns = false; // (Wine 11's client: GetCurrentPattern is a stub)
    std::atomic<bool> finished{false};

    void run(HWND hwnd)
    {
        CoInitializeEx(nullptr, COINIT_MULTITHREADED);
        IUIAutomation *uia = nullptr;
        if (FAILED(CoCreateInstance(CLSID_CUIAutomation, nullptr, CLSCTX_INPROC_SERVER, IID_IUIAutomation,
                                    reinterpret_cast<void **>(&uia)))) {
            available = false;
            finished = true;
            return;
        }
        IUIAutomationElement *root = nullptr;
        IUIAutomationCondition *all = nullptr;
        IUIAutomationElementArray *found = nullptr;
        uia->ElementFromHandle(hwnd, &root);
        uia->CreateTrueCondition(&all);
        if (root && all)
            root->FindAll(TreeScope_Descendants, all, &found);
        int count = 0;
        if (found)
            found->get_Length(&count);
        for (int i = 0; i < count; ++i) {
            IUIAutomationElement *e = nullptr;
            found->GetElement(i, &e);
            BSTR name = nullptr;
            CONTROLTYPEID type = 0;
            e->get_CurrentName(&name);
            e->get_CurrentControlType(&type);
            std::string n;
            for (UINT k = 0; name && k < SysStringLen(name); ++k)
                n += name[k] < 0x80 ? char(name[k]) : '?';
            seen.push_back(std::to_string(type) + " " + n);
            IUnknown *pattern = nullptr;
            if (type == UIA_ButtonControlTypeId && e->GetCurrentPattern(UIA_InvokePatternId, &pattern) == E_NOTIMPL)
                noPatterns = true;
            if (pattern)
                pattern->Release();
            pattern = nullptr;
            if (type == UIA_ButtonControlTypeId && n == "Zapisz"
                && SUCCEEDED(e->GetCurrentPattern(UIA_InvokePatternId, &pattern)) && pattern) {
                invoked = SUCCEEDED(static_cast<IUIAutomationInvokePattern *>(pattern)->Invoke());
                pattern->Release();
            } else if (type == UIA_CheckBoxControlTypeId
                       && SUCCEEDED(e->GetCurrentPattern(UIA_TogglePatternId, &pattern)) && pattern) {
                toggled = SUCCEEDED(static_cast<IUIAutomationTogglePattern *>(pattern)->Toggle());
                pattern->Release();
            } else if (type == UIA_EditControlTypeId && n.rfind("Tytu", 0) == 0 // (not the read-only one)
                       && SUCCEEDED(e->GetCurrentPattern(UIA_ValuePatternId, &pattern)) && pattern) {
                BSTR value = SysAllocString(L"Zażółć");
                valueSet = SUCCEEDED(static_cast<IUIAutomationValuePattern *>(pattern)->SetValue(value));
                SysFreeString(value);
                pattern->Release();
            }
            SysFreeString(name);
            e->Release();
        }
        if (found)
            found->Release();
        if (all)
            all->Release();
        if (root)
            root->Release();
        uia->Release();
        CoUninitialize();
        finished = true;
    }
};

} // namespace

namespace {

std::u16string bstrText(BSTR b)
{
    std::u16string s = b ? std::u16string(reinterpret_cast<const char16_t *>(b), SysStringLen(b)) : u"";
    SysFreeString(b);
    return s;
}

// A node's property as UI Automation asks for it.
VARIANT property(IRawElementProviderSimple *p, PROPERTYID id)
{
    VARIANT v;
    VariantInit(&v);
    p->GetPropertyValue(id, &v);
    return v;
}
std::u16string nameOf(IRawElementProviderSimple *p)
{
    VARIANT v = property(p, UIA_NamePropertyId);
    return v.vt == VT_BSTR ? bstrText(v.bstrVal) : u"";
}
long controlTypeAt(IRawElementProviderSimple *p)
{
    VARIANT v = property(p, UIA_ControlTypePropertyId);
    return v.vt == VT_I4 ? v.lVal : 0;
}
bool flagOf(IRawElementProviderSimple *p, PROPERTYID id)
{
    VARIANT v = property(p, id);
    return v.vt == VT_BOOL && v.boolVal == VARIANT_TRUE;
}

IRawElementProviderSimple *simpleOf(IRawElementProviderFragment *f)
{
    IRawElementProviderSimple *s = nullptr;
    if (f) {
        f->QueryInterface(IID_IRawElementProviderSimple, reinterpret_cast<void **>(&s));
        f->Release();
    }
    return s;
}
IRawElementProviderFragment *fragmentOf(IRawElementProviderSimple *s)
{
    IRawElementProviderFragment *f = nullptr;
    s->QueryInterface(IID_IRawElementProviderFragment, reinterpret_cast<void **>(&f));
    return f;
}
IRawElementProviderSimple *go(IRawElementProviderSimple *from, NavigateDirection d)
{
    IRawElementProviderFragment *f = fragmentOf(from);
    IRawElementProviderFragment *to = nullptr;
    if (f) {
        f->Navigate(d, &to);
        f->Release();
    }
    return simpleOf(to);
}

// Every node under `root` (pre-order), as UIA walks them: first child, next sibling.
std::vector<IRawElementProviderSimple *> walk(IRawElementProviderSimple *root)
{
    std::vector<IRawElementProviderSimple *> all;
    for (IRawElementProviderSimple *c = go(root, NavigateDirection_FirstChild); c;) {
        all.push_back(c);
        for (IRawElementProviderSimple *d : walk(c))
            all.push_back(d);
        c = go(c, NavigateDirection_NextSibling);
    }
    return all;
}

} // namespace

TEST(uiAutomationProvidersInProcess)
{
    // The providers as UI Automation calls them, in this process (Wine's client stubs the patterns:
    // here they are called directly, everywhere).
    LiveWindow<Form> live({300, 200});
    exposeToUiAutomation(*live.host, *live.window);
    IRawElementProviderSimple *root = uiaRootProvider(*live.host);
    CHECK(root != nullptr);
    if (!root)
        return;
    CHECK(live.waitFor([&] { return !live.window->accessibilityTree().isEmpty(); }));
    // The root: the window's pane, hosted by its HWND, no runtime id of its own, no parent.
    CHECK_EQ(controlTypeAt(root), long(UIA_PaneControlTypeId));
    IRawElementProviderSimple *host = nullptr;
    CHECK_EQ(root->get_HostRawElementProvider(&host), S_OK);
    CHECK(host != nullptr);
    if (host)
        host->Release();
    ProviderOptions options{};
    root->get_ProviderOptions(&options);
    CHECK((options & ProviderOptions_ServerSideProvider) != 0);
    IRawElementProviderFragment *rootFragment = fragmentOf(root);
    SAFEARRAY *rootId = nullptr;
    rootFragment->GetRuntimeId(&rootId);
    CHECK(rootId == nullptr);
    CHECK(go(root, NavigateDirection_Parent) == nullptr);
    CHECK(go(root, NavigateDirection_NextSibling) == nullptr);

    const std::vector<IRawElementProviderSimple *> nodes = walk(root);
    IRawElementProviderSimple *save = nullptr, *done = nullptr, *field = nullptr, *readOnlyField = nullptr,
                              *heading = nullptr;
    for (IRawElementProviderSimple *n : nodes) {
        const long type = controlTypeAt(n);
        const std::u16string name = nameOf(n);
        if (type == UIA_ButtonControlTypeId && name == u"Zapisz")
            save = n;
        else if (type == UIA_CheckBoxControlTypeId && name == u"Gotowe")
            done = n;
        else if (type == UIA_EditControlTypeId && name == u"Ścieżka")
            readOnlyField = n;
        else if (type == UIA_EditControlTypeId)
            field = n;
        else if (type == UIA_TextControlTypeId && name == u"Formularz")
            heading = n;
    }
    // A heading's level (HeadingLevel2); none on a button.
    CHECK(heading != nullptr);
    if (heading) {
        VARIANT level = property(heading, 30173);
        CHECK(level.vt == VT_I4 && level.lVal == 80052);
    }
    CHECK(property(save ? save : root, 30173).vt == VT_EMPTY);
    // A read-only field: a value, read-only.
    CHECK(readOnlyField != nullptr);
    if (readOnlyField) {
        IUnknown *p = nullptr;
        readOnlyField->GetPatternProvider(UIA_ValuePatternId, &p);
        IValueProvider *v = nullptr;
        if (p) {
            p->QueryInterface(IID_IValueProvider, reinterpret_cast<void **>(&v));
            p->Release();
        }
        CHECK(v != nullptr);
        if (v) {
            BOOL ro = FALSE;
            v->get_IsReadOnly(&ro);
            CHECK(ro);
            BSTR text = nullptr;
            v->get_Value(&text);
            CHECK(bstrText(text) == u"tylko do odczytu");
            v->Release();
        }
    }
    CHECK(save && done && field);
    if (!save || !done || !field)
        return;
    // Navigation agrees with itself: the last child's previous sibling, a child's parent.
    IRawElementProviderSimple *last = go(root, NavigateDirection_LastChild);
    CHECK(last != nullptr);
    IRawElementProviderSimple *beforeLast = last ? go(last, NavigateDirection_PreviousSibling) : nullptr;
    CHECK(beforeLast != nullptr);
    IRawElementProviderSimple *first = go(root, NavigateDirection_FirstChild);
    CHECK(first && go(first, NavigateDirection_PreviousSibling) == nullptr);
    IRawElementProviderSimple *parent = go(save, NavigateDirection_Parent);
    CHECK(parent != nullptr);
    // Properties.
    CHECK(flagOf(save, UIA_IsEnabledPropertyId));
    CHECK(!flagOf(save, UIA_IsOffscreenPropertyId));
    CHECK(!flagOf(save, UIA_IsPasswordPropertyId));
    CHECK(flagOf(save, UIA_IsControlElementPropertyId));
    CHECK(flagOf(save, UIA_IsContentElementPropertyId));
    CHECK(flagOf(field, UIA_IsKeyboardFocusablePropertyId));
    VARIANT framework = property(save, UIA_FrameworkIdPropertyId);
    CHECK(framework.vt == VT_BSTR && bstrText(framework.bstrVal) == u"Atrament");
    VARIANT automationId = property(save, UIA_AutomationIdPropertyId);
    CHECK(automationId.vt == VT_BSTR && !bstrText(automationId.bstrVal).empty());
    VARIANT help = property(save, UIA_HelpTextPropertyId);
    CHECK(help.vt == VT_EMPTY); // (no description)
    VARIANT unknown = property(save, UIA_ItemStatusPropertyId);
    CHECK(unknown.vt == VT_EMPTY);
    // A runtime id: UiaAppendRuntimeId and the node's id, two nodes' differ.
    const auto runtimeId = [](IRawElementProviderSimple *p) {
        std::vector<int> id;
        IRawElementProviderFragment *f = fragmentOf(p);
        SAFEARRAY *a = nullptr;
        f->GetRuntimeId(&a);
        f->Release();
        for (LONG i = 0; a && i < LONG(a->rgsabound[0].cElements); ++i) {
            int v = 0;
            SafeArrayGetElement(a, &i, &v);
            id.push_back(v);
        }
        if (a)
            SafeArrayDestroy(a);
        return id;
    };
    const std::vector<int> saveId = runtimeId(save), doneId = runtimeId(done);
    CHECK_EQ(saveId.size(), 3u);
    CHECK(!saveId.empty() && saveId[0] == UiaAppendRuntimeId);
    CHECK(saveId != doneId);
    // Bounds on the screen: the client area's origin plus the node's rectangle at the scale.
    IRawElementProviderFragment *saveFragment = fragmentOf(save);
    UiaRect bounds{};
    saveFragment->get_BoundingRectangle(&bounds);
    POINT origin{0, 0};
    ClientToScreen(live.hwnd, &origin);
    {
        const AccessibilityTree &tree = live.window->accessibilityTree();
        const AccessibilityNode *node = nullptr;
        for (const AccessibilityNode *n : tree.nodes())
            if (n->role == Role::Button && n->name == u"Zapisz")
                node = n;
        CHECK(node != nullptr);
        const float k = live.host->scaleFactor();
        if (node) {
            CHECK_EQ(bounds.left, double(origin.x + node->bounds.origin.x * k));
            CHECK_EQ(bounds.top, double(origin.y + node->bounds.origin.y * k));
            CHECK_EQ(bounds.width, double(node->bounds.size.width * k));
            CHECK_EQ(bounds.height, double(node->bounds.size.height * k));
        }
    }
    // Hit test and the fragment root.
    IRawElementProviderFragmentRoot *fragmentRoot = nullptr;
    root->QueryInterface(IID_IRawElementProviderFragmentRoot, reinterpret_cast<void **>(&fragmentRoot));
    CHECK(fragmentRoot != nullptr);
    IRawElementProviderFragmentRoot *notRoot = nullptr;
    CHECK_EQ(save->QueryInterface(IID_IRawElementProviderFragmentRoot, reinterpret_cast<void **>(&notRoot)),
             E_NOINTERFACE);
    IRawElementProviderFragment *hit = nullptr;
    fragmentRoot->ElementProviderFromPoint(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2, &hit);
    IRawElementProviderSimple *hitSimple = simpleOf(hit);
    CHECK(hitSimple && (nameOf(hitSimple) == u"Zapisz" || nameOf(hitSimple) == u""));
    IRawElementProviderFragmentRoot *ownRoot = nullptr;
    saveFragment->get_FragmentRoot(&ownRoot);
    CHECK(ownRoot != nullptr);
    // Patterns: the button is invoked, not toggled; the checkbox toggles; the field has a value.
    IUnknown *pattern = nullptr;
    save->GetPatternProvider(UIA_TogglePatternId, &pattern);
    CHECK(pattern == nullptr);
    save->GetPatternProvider(UIA_ValuePatternId, &pattern);
    CHECK(pattern == nullptr);
    save->GetPatternProvider(UIA_RangeValuePatternId, &pattern);
    CHECK(pattern == nullptr);
    save->GetPatternProvider(UIA_InvokePatternId, &pattern);
    CHECK(pattern != nullptr);
    IInvokeProvider *invoke = nullptr;
    if (pattern) {
        pattern->QueryInterface(IID_IInvokeProvider, reinterpret_cast<void **>(&invoke));
        pattern->Release();
    }
    CHECK(invoke != nullptr);
    if (invoke) {
        CHECK_EQ(invoke->Invoke(), S_OK);
        invoke->Release();
    }
    IUnknown *togglePattern = nullptr;
    done->GetPatternProvider(UIA_TogglePatternId, &togglePattern);
    IToggleProvider *toggle = nullptr;
    if (togglePattern) {
        togglePattern->QueryInterface(IID_IToggleProvider, reinterpret_cast<void **>(&toggle));
        togglePattern->Release();
    }
    CHECK(toggle != nullptr);
    ToggleState state = ToggleState_Indeterminate;
    if (toggle) {
        toggle->get_ToggleState(&state);
        CHECK_EQ(state, ToggleState_Off);
        CHECK_EQ(toggle->Toggle(), S_OK);
    }
    IUnknown *valuePattern = nullptr;
    field->GetPatternProvider(UIA_ValuePatternId, &valuePattern);
    IValueProvider *value = nullptr;
    if (valuePattern) {
        valuePattern->QueryInterface(IID_IValueProvider, reinterpret_cast<void **>(&value));
        valuePattern->Release();
    }
    CHECK(value != nullptr);
    if (value) {
        BOOL readOnly = TRUE;
        value->get_IsReadOnly(&readOnly);
        CHECK(!readOnly);
        CHECK_EQ(value->SetValue(L"Zażółć"), S_OK);
    }
    // The slider: its range, a step, a value set.
    IRawElementProviderSimple *volume = nullptr;
    for (IRawElementProviderSimple *n : nodes)
        if (controlTypeAt(n) == UIA_SliderControlTypeId)
            volume = n;
    CHECK(volume != nullptr);
    IRangeValueProvider *range = nullptr;
    if (volume) {
        CHECK_EQ(nameOf(volume), std::u16string(u"Głośność"));
        IUnknown *rangePattern = nullptr;
        volume->GetPatternProvider(UIA_RangeValuePatternId, &rangePattern);
        if (rangePattern) {
            rangePattern->QueryInterface(IID_IRangeValueProvider, reinterpret_cast<void **>(&range));
            rangePattern->Release();
        }
        IUnknown *none = nullptr;
        volume->GetPatternProvider(UIA_ValuePatternId, &none);
        CHECK(none == nullptr); // (a number: RangeValue, not Value)
        volume->GetPatternProvider(UIA_InvokePatternId, &none);
        CHECK(none == nullptr);
    }
    CHECK(range != nullptr);
    if (range) {
        double v = -1, lo = -1, hi = -1, smallStep = -1, largeStep = -1; // (not "small": a macro of rpcndr.h)
        BOOL readOnly = TRUE;
        range->get_Value(&v);
        range->get_Minimum(&lo);
        range->get_Maximum(&hi);
        range->get_SmallChange(&smallStep);
        range->get_LargeChange(&largeStep);
        range->get_IsReadOnly(&readOnly);
        CHECK_EQ(v, 30.0);
        CHECK_EQ(lo, 0.0);
        CHECK_EQ(hi, 100.0);
        CHECK_EQ(smallStep, 5.0);
        CHECK_EQ(largeStep, 50.0);
        CHECK(!readOnly);
        CHECK_EQ(range->SetValue(40.0), S_OK);
    }
    // Actions run by the loop, not inside UIA's call.
    const auto form = [&]() -> const Form & { return live.view.read(*live.app); };
    CHECK_EQ(form().saved, 0);
    CHECK(live.waitFor([&] { return form().saved == 1 && form().done; }, 5s));
    CHECK(form().field.read(*live.app).text() == u"Zażółć");
    CHECK(live.waitFor([&] { return form().volume == 40; }, 5s));
    live.waitFor([] { return false; }, 100ms);
    if (range) {
        double v = -1;
        range->get_Value(&v);
        CHECK_EQ(v, 40.0);
        range->Release();
    }
    if (toggle) {
        toggle->get_ToggleState(&state);
        CHECK_EQ(state, ToggleState_On);
        toggle->Release();
    }
    if (value) {
        BSTR text = nullptr;
        value->get_Value(&text);
        CHECK(bstrText(text) == u"Zażółć");
    }
    // Focus: the field's, after its click by SetFocus.
    IRawElementProviderFragment *fieldFragment = fragmentOf(field);
    CHECK_EQ(fieldFragment->SetFocus(), S_OK);
    live.waitFor([] { return false; }, 100ms);
    CHECK(flagOf(field, UIA_HasKeyboardFocusPropertyId));
    IRawElementProviderFragment *focused = nullptr;
    fragmentRoot->GetFocus(&focused);
    IRawElementProviderSimple *focusedSimple = simpleOf(focused);
    CHECK(focusedSimple && controlTypeAt(focusedSimple) == UIA_EditControlTypeId);
    // A button cannot be given a value.
    IRawElementProviderFragment *saveAgain = fragmentOf(save);
    // The window gone: its providers answer UIA_E_ELEMENTNOTAVAILABLE.
    live.app.reset();
    live.host.reset();
    VARIANT gone;
    VariantInit(&gone);
    CHECK_EQ(save->GetPropertyValue(UIA_NamePropertyId, &gone), HRESULT(0x80040201L));
    UiaRect none{};
    CHECK_EQ(saveAgain->get_BoundingRectangle(&none), HRESULT(0x80040201L));
    IRawElementProviderFragment *nowhere = nullptr;
    CHECK_EQ(saveAgain->Navigate(NavigateDirection_Parent, &nowhere), HRESULT(0x80040201L));
    if (value) {
        BSTR text = nullptr;
        CHECK_EQ(value->get_Value(&text), HRESULT(0x80040201L));
        value->Release();
    }
    for (IRawElementProviderSimple *p : {focusedSimple, hitSimple, parent, first, beforeLast, last})
        if (p)
            p->Release();
    for (IRawElementProviderSimple *n : nodes)
        n->Release();
    for (IUnknown *u :
         std::initializer_list<IUnknown *>{saveAgain, fieldFragment, ownRoot, fragmentRoot, saveFragment, rootFragment})
        if (u)
            u->Release();
    root->Release();
}

TEST(uiAutomationTextPattern)
{
    // A reader's caret in a field: the text by ranges — the document, the selection, units, a
    // search, the rectangles on the screen, a range selected.
    LiveWindow<Form> live({300, 220});
    exposeToUiAutomation(*live.host, *live.window);
    IRawElementProviderSimple *root = uiaRootProvider(*live.host);
    CHECK(root != nullptr);
    if (!root)
        return;
    live.click({60, 120});
    CHECK(live.waitFor([&] { return !live.window->accessibilityTree().isEmpty(); }));
    for (const char16_t c : std::u16string(u"Ala ma kota"))
        PostMessageW(live.hwnd, WM_CHAR, WPARAM(c), 1);
    const auto fieldText = [&] { return live.view.read(*live.app).field.read(*live.app).text(); };
    CHECK(live.waitFor([&] { return fieldText() == u"Ala ma kota"; }));
    live.waitFor([] { return false; }, 100ms);
    IRawElementProviderSimple *field = nullptr;
    for (IRawElementProviderSimple *n : walk(root)) {
        if (!field && controlTypeAt(n) == UIA_EditControlTypeId && nameOf(n) == u"Tytuł")
            field = n;
        else
            n->Release();
    }
    CHECK(field != nullptr);
    if (!field) {
        root->Release();
        return;
    }
    IUnknown *pattern = nullptr;
    field->GetPatternProvider(UIA_TextPatternId, &pattern);
    ITextProvider *text = nullptr;
    if (pattern) {
        pattern->QueryInterface(IID_ITextProvider, reinterpret_cast<void **>(&text));
        pattern->Release();
    }
    CHECK(text != nullptr);
    if (!text) {
        field->Release();
        root->Release();
        return;
    }
    const auto textOf = [](ITextRangeProvider *r, int most = -1) {
        BSTR b = nullptr;
        r->GetText(most, &b);
        return bstrText(b);
    };
    SupportedTextSelection supported{};
    text->get_SupportedTextSelection(&supported);
    CHECK_EQ(supported, SupportedTextSelection_Single);
    // TextPattern2's caret: the focused field's, at the text's end.
    {
        IUnknown *second = nullptr;
        field->GetPatternProvider(UIA_TextPattern2Id, &second);
        ITextProvider2 *text2 = nullptr;
        if (second) {
            second->QueryInterface(IID_ITextProvider2, reinterpret_cast<void **>(&text2));
            second->Release();
        }
        CHECK(text2 != nullptr);
        if (text2) {
            BOOL active = FALSE;
            ITextRangeProvider *caretRange = nullptr;
            CHECK_EQ(text2->GetCaretRange(&active, &caretRange), S_OK);
            CHECK(active);
            CHECK(caretRange && textOf(caretRange).empty());
            if (caretRange) {
                ITextRangeProvider *whole = nullptr;
                text->get_DocumentRange(&whole);
                int d = -1;
                caretRange->CompareEndpoints(TextPatternRangeEndpoint_Start, whole, TextPatternRangeEndpoint_End, &d);
                CHECK_EQ(d, 0);
                whole->Release();
                caretRange->Release();
            }
            text2->Release();
        }
    }
    ITextRangeProvider *document = nullptr;
    text->get_DocumentRange(&document);
    CHECK(textOf(document) == u"Ala ma kota");
    CHECK(textOf(document, 3) == u"Ala");
    // The caret: at the end, degenerate.
    SAFEARRAY *selections = nullptr;
    text->GetSelection(&selections);
    ITextRangeProvider *caret = nullptr;
    if (selections) {
        LONG i = 0;
        IUnknown *u = nullptr;
        SafeArrayGetElement(selections, &i, &u);
        if (u) {
            u->QueryInterface(IID_ITextRangeProvider, reinterpret_cast<void **>(&caret));
            u->Release();
        }
        SafeArrayDestroy(selections);
    }
    CHECK(caret != nullptr);
    if (caret) {
        CHECK(textOf(caret).empty());
        int d = 0;
        caret->CompareEndpoints(TextPatternRangeEndpoint_Start, document, TextPatternRangeEndpoint_End, &d);
        CHECK_EQ(d, 0);
        // Back a word and expand: "kota".
        int moved = 0;
        caret->Move(TextUnit_Word, -1, &moved);
        CHECK_EQ(moved, -1);
        caret->ExpandToEnclosingUnit(TextUnit_Word);
        CHECK(textOf(caret) == u"kota");
        // A character further: "ota"'s first.
        ITextRangeProvider *letter = nullptr;
        caret->Clone(&letter);
        BOOL same = FALSE;
        letter->Compare(caret, &same);
        CHECK(same);
        letter->Move(TextUnit_Character, 1, &moved);
        CHECK(textOf(letter) == u"o");
        // The end moved back two characters: "k" … "ko".
        caret->MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, -2, &moved);
        CHECK_EQ(moved, -2);
        CHECK(textOf(caret) == u"ko");
        // A range's endpoint to another's.
        caret->MoveEndpointByRange(TextPatternRangeEndpoint_End, document, TextPatternRangeEndpoint_End);
        CHECK(textOf(caret) == u"kota");
        // Its rectangles on the screen: one line, right of the field's start.
        SAFEARRAY *rects = nullptr;
        caret->GetBoundingRectangles(&rects);
        CHECK(rects && rects->rgsabound[0].cElements == 4);
        if (rects) {
            double *v = nullptr;
            SafeArrayAccessData(rects, reinterpret_cast<void **>(&v));
            POINT origin{0, 0};
            ClientToScreen(live.hwnd, &origin);
            CHECK(v[0] > origin.x + 20 && v[2] > 10 && v[3] > 10);
            SafeArrayUnaccessData(rects);
            SafeArrayDestroy(rects);
        }
        // The enclosing element: the field.
        IRawElementProviderSimple *enclosing = nullptr;
        caret->GetEnclosingElement(&enclosing);
        CHECK(enclosing && controlTypeAt(enclosing) == UIA_EditControlTypeId);
        if (enclosing)
            enclosing->Release();
        // Read-only? Not this field.
        VARIANT ro;
        caret->GetAttributeValue(UIA_IsReadOnlyAttributeId, &ro);
        CHECK(ro.vt == VT_BOOL && ro.boolVal == VARIANT_FALSE);
        VARIANT font;
        caret->GetAttributeValue(UIA_FontNameAttributeId, &font);
        CHECK(font.vt == VT_BSTR && bstrText(font.bstrVal) == u"Brulion Inter");
        VariantClear(&font);
        // Selected: the field's selection is "kota".
        CHECK_EQ(caret->Select(), S_OK);
        CHECK(live.waitFor(
                [&] { return live.view.read(*live.app).field.read(*live.app).selection().range() == Range{7, 11}; }));
        letter->Release();
        caret->Release();
    }
    // A search, either way, ignoring case or not.
    ITextRangeProvider *found = nullptr;
    BSTR needle = SysAllocString(L"MA");
    document->FindText(needle, FALSE, TRUE, &found);
    CHECK(found && textOf(found) == u"ma");
    if (found)
        found->Release();
    found = nullptr;
    document->FindText(needle, FALSE, FALSE, &found);
    CHECK(found == nullptr);
    SysFreeString(needle);
    needle = SysAllocString(L"a");
    document->FindText(needle, TRUE, FALSE, &found);
    CHECK(found != nullptr);
    if (found) {
        int start = -1;
        found->CompareEndpoints(TextPatternRangeEndpoint_Start, document, TextPatternRangeEndpoint_Start, &start);
        CHECK_EQ(start, 10); // (the last 'a')
        found->Release();
    }
    SysFreeString(needle);
    // A point inside the text: a degenerate range there.
    ITextRangeProvider *atPoint = nullptr;
    POINT origin{0, 0};
    ClientToScreen(live.hwnd, &origin);
    text->RangeFromPoint(UiaPoint{double(origin.x), double(origin.y)}, &atPoint);
    CHECK(atPoint && textOf(atPoint).empty());
    if (atPoint)
        atPoint->Release();
    ITextRangeProvider *none = nullptr;
    CHECK_EQ(text->RangeFromChild(field, &none), E_INVALIDARG);
    CHECK_EQ(document->AddToSelection(), HRESULT(UIA_E_INVALIDOPERATION));
    document->Release();
    text->Release();
    field->Release();
    root->Release();
}

TEST(uiAutomationTextAttributes)
{
    // A field whose "ma" is bold: its text attributes by ranges — one value, mixed, a search by
    // value, the Format unit.
    LiveWindow<Form> live({300, 220});
    exposeToUiAutomation(*live.host, *live.window);
    const Entity<TextInput> fieldEntity = live.view.read(*live.app).field;
    fieldEntity.update(*live.app, [](TextInput &t, Context<TextInput> &cx) {
        t.setStyler(
                [](std::u16string_view s) {
                    std::vector<TextSpan> spans;
                    TextStyleRefinement bold;
                    bold.fontWeight = FontWeight{FontWeight::Bold};
                    if (const std::size_t at = s.find(u"ma"); at != std::u16string_view::npos)
                        spans.push_back(TextSpan{Range{int(at), int(at) + 2}, bold});
                    return spans;
                },
                cx);
    });
    IRawElementProviderSimple *root = uiaRootProvider(*live.host);
    CHECK(root != nullptr);
    if (!root)
        return;
    live.click({60, 120});
    CHECK(live.waitFor([&] { return !live.window->accessibilityTree().isEmpty(); }));
    for (const char16_t c : std::u16string(u"Ala ma kota"))
        PostMessageW(live.hwnd, WM_CHAR, WPARAM(c), 1);
    CHECK(live.waitFor([&] { return fieldEntity.read(*live.app).text() == u"Ala ma kota"; }));
    live.waitFor([] { return false; }, 100ms);
    IRawElementProviderSimple *field = nullptr;
    for (IRawElementProviderSimple *n : walk(root)) {
        if (!field && controlTypeAt(n) == UIA_EditControlTypeId && nameOf(n) == u"Tytuł")
            field = n;
        else
            n->Release();
    }
    IUnknown *pattern = nullptr;
    if (field)
        field->GetPatternProvider(UIA_TextPatternId, &pattern);
    ITextProvider *text = nullptr;
    if (pattern) {
        pattern->QueryInterface(IID_ITextProvider, reinterpret_cast<void **>(&text));
        pattern->Release();
    }
    CHECK(text != nullptr);
    if (!text) {
        if (field)
            field->Release();
        root->Release();
        return;
    }
    const auto textOf = [](ITextRangeProvider *r) {
        BSTR b = nullptr;
        r->GetText(-1, &b);
        return bstrText(b);
    };
    ITextRangeProvider *document = nullptr;
    text->get_DocumentRange(&document);
    // The whole text: one family and size, weights mixed.
    VARIANT v;
    document->GetAttributeValue(UIA_FontNameAttributeId, &v);
    CHECK(v.vt == VT_BSTR && bstrText(v.bstrVal) == u"Brulion Inter");
    VariantClear(&v);
    document->GetAttributeValue(UIA_FontSizeAttributeId, &v);
    CHECK(v.vt == VT_R8 && v.dblVal == 12.0); // 16 px
    document->GetAttributeValue(UIA_FontWeightAttributeId, &v);
    IUnknown *mixed = nullptr;
    UiaGetReservedMixedAttributeValue(&mixed);
    CHECK(v.vt == VT_UNKNOWN && v.punkVal == mixed);
    // The bold word by its weight; the last regular run searching backwards.
    VARIANT bold;
    bold.vt = VT_I4;
    bold.lVal = 700;
    ITextRangeProvider *found = nullptr;
    document->FindAttribute(UIA_FontWeightAttributeId, bold, FALSE, &found);
    CHECK(found && textOf(found) == u"ma");
    if (found) {
        found->GetAttributeValue(UIA_FontWeightAttributeId, &v);
        CHECK(v.vt == VT_I4 && v.lVal == 700);
        // The Format unit: the bold word, then the regular run after it.
        found->ExpandToEnclosingUnit(TextUnit_Format);
        CHECK(textOf(found) == u"ma");
        int moved = 0;
        found->Move(TextUnit_Format, 1, &moved);
        CHECK_EQ(moved, 1);
        CHECK(textOf(found) == u" kota");
        found->Release();
    }
    VARIANT regular;
    regular.vt = VT_I4;
    regular.lVal = 400;
    found = nullptr;
    document->FindAttribute(UIA_FontWeightAttributeId, regular, TRUE, &found);
    CHECK(found && textOf(found) == u" kota");
    if (found)
        found->Release();
    document->Release();
    text->Release();
    field->Release();
    root->Release();
}

// A paragraph of plain text with a bold word: a text node, no field.
struct Paragraph {
    AnyElement render(Window &, Context<Paragraph> &)
    {
        TextStyleRefinement bold;
        bold.fontWeight = FontWeight{FontWeight::Bold};
        const std::vector<TextSpan> spans{TextSpan{Range{7, 12}, bold}};
        return div()
                .sizeFull()
                .p(10)
                .bg(rgb(0xffffff))
                .textSize(16)
                .fontFamily(u"Brulion Inter")
                .child(div().w(260).child(Text(u"Zażółć gęślą jaźń").spans(spans)));
    }
};

TEST(uiAutomationTextOfAParagraph)
{
    // A reader's caret over text that is not a field: the Text pattern of a text node — its text,
    // its attributes, no selection.
    LiveWindow<Paragraph> live({300, 120});
    exposeToUiAutomation(*live.host, *live.window);
    IRawElementProviderSimple *root = uiaRootProvider(*live.host);
    CHECK(root != nullptr);
    if (!root)
        return;
    CHECK(live.waitFor([&] { return !live.window->accessibilityTree().isEmpty(); }));
    IRawElementProviderSimple *paragraph = nullptr;
    for (IRawElementProviderSimple *n : walk(root)) {
        if (!paragraph && controlTypeAt(n) == UIA_TextControlTypeId && nameOf(n) == u"Zażółć gęślą jaźń")
            paragraph = n;
        else
            n->Release();
    }
    CHECK(paragraph != nullptr);
    IUnknown *pattern = nullptr;
    if (paragraph)
        paragraph->GetPatternProvider(UIA_TextPatternId, &pattern);
    ITextProvider *text = nullptr;
    if (pattern) {
        pattern->QueryInterface(IID_ITextProvider, reinterpret_cast<void **>(&text));
        pattern->Release();
    }
    CHECK(text != nullptr);
    if (!text) {
        if (paragraph)
            paragraph->Release();
        root->Release();
        return;
    }
    SupportedTextSelection supported{};
    text->get_SupportedTextSelection(&supported);
    CHECK_EQ(supported, SupportedTextSelection_None);
    // No caret in a paragraph: TextPattern2 says so.
    {
        IUnknown *second = nullptr;
        paragraph->GetPatternProvider(UIA_TextPattern2Id, &second);
        ITextProvider2 *text2 = nullptr;
        if (second) {
            second->QueryInterface(IID_ITextProvider2, reinterpret_cast<void **>(&text2));
            second->Release();
        }
        CHECK(text2 != nullptr);
        if (text2) {
            BOOL active = TRUE;
            ITextRangeProvider *caretRange = nullptr;
            text2->GetCaretRange(&active, &caretRange);
            CHECK(!active);
            if (caretRange)
                caretRange->Release();
            text2->Release();
        }
    }
    SAFEARRAY *selections = nullptr;
    text->GetSelection(&selections);
    CHECK(selections && selections->rgsabound[0].cElements == 0);
    if (selections)
        SafeArrayDestroy(selections);
    ITextRangeProvider *document = nullptr;
    text->get_DocumentRange(&document);
    BSTR b = nullptr;
    document->GetText(-1, &b);
    CHECK(bstrText(b) == u"Zażółć gęślą jaźń");
    VARIANT bold;
    bold.vt = VT_I4;
    bold.lVal = 700;
    ITextRangeProvider *found = nullptr;
    document->FindAttribute(UIA_FontWeightAttributeId, bold, FALSE, &found);
    CHECK(found != nullptr);
    if (found) {
        found->GetText(-1, &b);
        CHECK(bstrText(b) == u"gęślą");
        found->Release();
    }
    VARIANT readOnly;
    document->GetAttributeValue(UIA_IsReadOnlyAttributeId, &readOnly);
    CHECK(readOnly.vt == VT_BOOL && readOnly.boolVal == VARIANT_TRUE);
    document->Release();
    text->Release();
    paragraph->Release();
    root->Release();
}

// A "more" button that expands, two tabs, a list that scrolls.
struct Panels {
    bool open = false;
    int tab = 0;
    AnyElement render(Window &, Context<Panels> &cx)
    {
        std::vector<AnyElement> rows;
        for (int i = 0; i < 30; ++i)
            rows.push_back(
                    div().h(20).flexShrink0().child(text(u"wiersz " + std::u16string(1, char16_t(u'a' + i % 26)))));
        const auto tabButton = [&](int i, std::u16string_view name) {
            return div()
                    .id(i == 0 ? u"t0" : u"t1")
                    .role(Role::Tab)
                    .selected(tab == i)
                    .p(4)
                    .onClick(cx.listener([i](Panels &p, const ClickEvent &, Window &, Context<Panels> &c) {
                        p.tab = i;
                        c.notify();
                    }))
                    .child(text(std::u16string(name)));
        };
        return div()
                .sizeFull()
                .flexCol()
                .gap(4)
                .p(8)
                .bg(rgb(0xffffff))
                .textSize(14)
                .fontFamily(u"Brulion Inter")
                .child(div().id(u"more")
                               .p(4)
                               .expanded(open)
                               .onClick(cx.listener([](Panels &p, const ClickEvent &, Window &, Context<Panels> &c) {
                                   p.open = !p.open;
                                   c.notify();
                               }))
                               .child(text(u"Więcej")))
                .child(div().flexRow()
                               .gap(4)
                               .role(Role::TabList)
                               .child(tabButton(0, u"Dziennik"))
                               .child(tabButton(1, u"Zadania")))
                .child(div().id(u"rows").h(100).flexCol().overflowYScroll().children(std::move(rows)));
    }
};

TEST(uiAutomationExpandSelectScroll)
{
    // A reader expands a button, selects a tab and scrolls a list through the patterns.
    LiveWindow<Panels> live({300, 220});
    exposeToUiAutomation(*live.host, *live.window);
    IRawElementProviderSimple *root = uiaRootProvider(*live.host);
    CHECK(root != nullptr);
    if (!root)
        return;
    CHECK(live.waitFor([&] { return !live.window->accessibilityTree().isEmpty(); }));
    IRawElementProviderSimple *more = nullptr, *tab = nullptr, *pane = nullptr;
    for (IRawElementProviderSimple *n : walk(root)) {
        const long type = controlTypeAt(n);
        if (!more && type == UIA_ButtonControlTypeId && nameOf(n) == u"Więcej")
            more = n;
        else if (!tab && type == UIA_TabItemControlTypeId && nameOf(n) == u"Zadania")
            tab = n;
        else if (!pane) {
            IUnknown *scroll = nullptr;
            n->GetPatternProvider(UIA_ScrollPatternId, &scroll);
            if (scroll) {
                scroll->Release();
                pane = n;
            } else {
                n->Release();
            }
        } else {
            n->Release();
        }
    }
    CHECK(more && tab && pane);
    const auto pattern = [](IRawElementProviderSimple *n, PATTERNID id, REFIID iid) -> void * {
        IUnknown *u = nullptr;
        void *out = nullptr;
        if (n)
            n->GetPatternProvider(id, &u);
        if (u) {
            u->QueryInterface(iid, &out);
            u->Release();
        }
        return out;
    };
    if (auto *ec = static_cast<IExpandCollapseProvider *>(
                pattern(more, UIA_ExpandCollapsePatternId, IID_IExpandCollapseProvider))) {
        ExpandCollapseState state{};
        ec->get_ExpandCollapseState(&state);
        CHECK_EQ(state, ExpandCollapseState_Collapsed);
        CHECK_EQ(ec->Expand(), S_OK);
        CHECK(live.waitFor([&] { return live.view.read(*live.app).open; }));
        live.waitFor([] { return false; }, 50ms);
        ec->get_ExpandCollapseState(&state);
        CHECK_EQ(state, ExpandCollapseState_Expanded);
        CHECK_EQ(ec->Expand(), S_OK); // (already: stays expanded)
        live.waitFor([] { return false; }, 50ms);
        CHECK(live.view.read(*live.app).open);
        ec->Release();
    } else {
        CHECK(!"no ExpandCollapse pattern");
    }
    if (auto *si = static_cast<ISelectionItemProvider *>(
                pattern(tab, UIA_SelectionItemPatternId, IID_ISelectionItemProvider))) {
        BOOL selected = TRUE;
        si->get_IsSelected(&selected);
        CHECK(!selected);
        CHECK_EQ(si->Select(), S_OK);
        CHECK(live.waitFor([&] { return live.view.read(*live.app).tab == 1; }));
        live.waitFor([] { return false; }, 50ms);
        si->get_IsSelected(&selected);
        CHECK(selected);
        IRawElementProviderSimple *container = nullptr;
        si->get_SelectionContainer(&container);
        CHECK(container && controlTypeAt(container) == UIA_TabControlTypeId);
        if (container)
            container->Release();
        si->Release();
    } else {
        CHECK(!"no SelectionItem pattern");
    }
    if (auto *sc = static_cast<IScrollProvider *>(pattern(pane, UIA_ScrollPatternId, IID_IScrollProvider))) {
        BOOL vertical = FALSE, horizontal = TRUE;
        sc->get_VerticallyScrollable(&vertical);
        sc->get_HorizontallyScrollable(&horizontal);
        CHECK(vertical && !horizontal);
        double percent = -2, view = 0;
        sc->get_VerticalScrollPercent(&percent);
        sc->get_VerticalViewSize(&view);
        CHECK_EQ(percent, 0.0);
        CHECK(view > 10 && view < 50); // 100 px of 600
        CHECK_EQ(sc->SetScrollPercent(kNoScroll, 100), S_OK);
        live.waitFor([] { return false; }, 100ms);
        sc->get_VerticalScrollPercent(&percent);
        CHECK(std::abs(percent - 100) < 0.5);
        CHECK_EQ(sc->Scroll(ScrollAmount_NoAmount, ScrollAmount_LargeDecrement), S_OK);
        live.waitFor([] { return false; }, 100ms);
        sc->get_VerticalScrollPercent(&percent);
        CHECK(percent > 50 && percent < 100);
        sc->Release();
    } else {
        CHECK(!"no Scroll pattern");
    }
    for (IRawElementProviderSimple *n : {more, tab, pane})
        if (n)
            n->Release();
    root->Release();
}

TEST(uiAutomationReadsAndActs)
{
    LiveWindow<Form> live({300, 200});
    exposeToUiAutomation(*live.host, *live.window);
    UiaClient client;
    std::thread reader([&] { client.run(live.hwnd); });
    live.waitFor([&] { return client.finished.load(); }, 20s);
    reader.join();
    if (!client.available)
        SKIP("no UI Automation client (CUIAutomation)");
    std::string listed;
    for (const std::string &s : client.seen)
        listed += s + "; ";
    std::printf("      UIA: %s\n", listed.c_str());
    const auto has = [&](const std::string &s) {
        return std::find(client.seen.begin(), client.seen.end(), s) != client.seen.end();
    };
    CHECK(has("50000 Zapisz"));
    CHECK(has("50002 Gotowe"));
    CHECK(has("50004 Tytu?"));
    if (client.noPatterns) {
        std::printf("      (the client gives no patterns: the actions are checked on Windows)\n");
        return;
    }
    CHECK(client.invoked);
    CHECK(client.toggled);
    CHECK(client.valueSet);
    const auto form = [&]() -> const Form & { return live.view.read(*live.app); };
    CHECK(live.waitFor([&] { return form().saved == 1 && form().done; }, 5s));
    CHECK_EQ(form().saved, 1);
    CHECK(form().done);
    CHECK(form().field.read(*live.app).text() == u"Zażółć");
}

TEST(appearanceFollowsWindowsSettings)
{
    // Dark apps turned on in Settings: Windows writes the value and tells the windows; the window
    // gives the new appearance (PlatformWindow::appearance) and calls appearanceChanged once.
    LiveWindow<Sample> live({240, 80});
    const wchar_t *key = L"Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    DWORD before = 1, size = sizeof before;
    const bool wasSet =
            RegGetValueW(HKEY_CURRENT_USER, key, L"AppsUseLightTheme", RRF_RT_REG_DWORD, nullptr, &before, &size)
            == ERROR_SUCCESS;
    const auto setLight = [key](DWORD light) {
        RegSetKeyValueW(HKEY_CURRENT_USER, key, L"AppsUseLightTheme", REG_DWORD, &light, sizeof light);
    };
    int told = 0;
    auto callbacks = live.host->callbacks();
    const auto frameworks = callbacks.appearanceChanged;
    callbacks.appearanceChanged = [&told, frameworks] {
        ++told;
        if (frameworks)
            frameworks();
    };
    live.host->setCallbacks(callbacks);
    const bool wasDark = live.host->appearance().dark;
    setLight(wasDark ? 1 : 0);
    SendMessageW(live.hwnd, WM_SETTINGCHANGE, 0, reinterpret_cast<LPARAM>(L"ImmersiveColorSet"));
    const bool contrast = live.host->appearance().highContrast;
    if (!contrast) {
        CHECK_EQ(live.host->appearance().dark, !wasDark);
        CHECK_EQ(live.platform->appearance().dark, !wasDark);
        CHECK_EQ(told, 1);
    }
    // Told once a change: the same setting again is no change.
    SendMessageW(live.hwnd, WM_SETTINGCHANGE, 0, reinterpret_cast<LPARAM>(L"ImmersiveColorSet"));
    CHECK_EQ(told, contrast ? 0 : 1);
    if (wasSet)
        setLight(before);
    else
        RegDeleteKeyValueW(HKEY_CURRENT_USER, key, L"AppsUseLightTheme");
    SendMessageW(live.hwnd, WM_SETTINGCHANGE, 0, reinterpret_cast<LPARAM>(L"ImmersiveColorSet"));
    CHECK_EQ(live.host->appearance().dark, wasDark);
}

TEST(dragAndDropThroughOle)
{
    // What OLE does with a drop over the window: the data object's offer, the moves, the drop —
    // into the window's callbacks; the app's own data object (startDrag's) carries text and files.
    LiveWindow<Sample> live({240, 80});
    DragData sent;
    sent.texts.push_back({"text/plain", u"Zażółć gęślą jaźń"});
    sent.files = {utf8Of(u"C:\\Notatki\\dziennik.md"), utf8Of(u"C:\\Notatki\\łąka 😀.png")};
    IDataObject *object = makeDataObject(sent);
    const DragOffer offer = offerOf(object, DROPEFFECT_COPY | DROPEFFECT_MOVE);
    CHECK(std::find(offer.mimeTypes.begin(), offer.mimeTypes.end(), "text/plain") != offer.mimeTypes.end());
    CHECK(std::find(offer.mimeTypes.begin(), offer.mimeTypes.end(), "text/uri-list") != offer.mimeTypes.end());
    CHECK_EQ(offer.allowed, dropActions({DropAction::Copy, DropAction::Move}));
    const DragData read = dataOf(object);
    CHECK_EQ(read.texts.size(), 1u);
    if (!read.texts.empty())
        CHECK(read.texts[0].second == u"Zażółć gęślą jaźń");
    CHECK(read.files == sent.files);

    // The window's drop target, its callbacks replaced by a recorder.
    std::vector<std::string> events;
    Point last;
    DragData dropped;
    PlatformWindow::Callbacks callbacks = live.host->callbacks();
    callbacks.dragEntered = [&](Point p, const DragOffer &o) {
        events.push_back("entered " + std::to_string(o.mimeTypes.size()));
        last = p;
        return DropAction::Copy;
    };
    callbacks.dragMoved = [&](Point p) {
        events.push_back("moved");
        last = p;
        return p.x < 100 ? DropAction::Move : DropAction::None;
    };
    callbacks.dragLeft = [&] { events.push_back("left"); };
    callbacks.dropped = [&](Point p, const DragData &d, DropAction a) {
        events.push_back(a == DropAction::Move ? "dropped move" : "dropped other");
        last = p;
        dropped = d;
        return true;
    };
    live.host->setCallbacks(callbacks);
    IDropTarget *target = Win32Platform::dropTargetOf(*live.host);
    CHECK(target != nullptr);
    if (target) {
        const float s = live.host->scaleFactor();
        POINT client{LONG(std::lround(20 * s)), LONG(std::lround(10 * s))};
        ClientToScreen(live.hwnd, &client);
        POINTL at{client.x, client.y};
        DWORD effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        CHECK_EQ(target->DragEnter(object, MK_LBUTTON, at, &effect), S_OK);
        CHECK_EQ(effect, DWORD(DROPEFFECT_COPY));
        CHECK(std::abs(last.x - 20) < 0.01f && std::abs(last.y - 10) < 0.01f);
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        CHECK_EQ(target->DragOver(MK_LBUTTON, at, &effect), S_OK);
        CHECK_EQ(effect, DWORD(DROPEFFECT_MOVE));
        // Over a part that refuses it.
        POINTL away{at.x + LONG(std::lround(150 * s)), at.y}; // (not "far": a macro of windows.h)
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target->DragOver(MK_LBUTTON, away, &effect);
        CHECK_EQ(effect, DWORD(DROPEFFECT_NONE));
        CHECK_EQ(target->DragLeave(), S_OK);
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target->DragEnter(object, MK_LBUTTON, at, &effect);
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target->DragOver(MK_LBUTTON, at, &effect);
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        CHECK_EQ(target->Drop(object, MK_LBUTTON, at, &effect), S_OK);
        CHECK_EQ(effect, DWORD(DROPEFFECT_MOVE));
        // Dropped as soon as it entered (no move between): the entering's choice.
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        target->DragEnter(object, MK_LBUTTON, at, &effect);
        effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;
        CHECK_EQ(target->Drop(object, MK_LBUTTON, at, &effect), S_OK);
        CHECK_EQ(effect, DWORD(DROPEFFECT_COPY));
        target->Release();
    }
    CHECK(events
          == (std::vector<std::string>{"entered 2", "moved", "moved", "left", "entered 2", "moved", "dropped move",
                                       "entered 2", "dropped other"}));
    CHECK(dropped.files == sent.files);
    CHECK(!dropped.texts.empty() && dropped.texts[0].second == u"Zażółć gęślą jaźń");
    object->Release();
}

TEST(dragOutDropsIntoAWindow)
{
    // A real drag out: startDrag's modal loop (DoDragDrop) driven by real mouse input — a press, a
    // move over a window, a release — and dropped on that window's own drop target.
    LiveWindow<Sample> live({240, 80});
    std::vector<std::string> events;
    DragData dropped;
    PlatformWindow::Callbacks callbacks = live.host->callbacks();
    callbacks.dragEntered = [&](Point, const DragOffer &) {
        events.push_back("entered");
        return DropAction::Copy;
    };
    callbacks.dragMoved = [&](Point) {
        if (events.back() != "moved")
            events.push_back("moved");
        return DropAction::Copy;
    };
    callbacks.dragLeft = [&] { events.push_back("left"); };
    callbacks.dropped = [&](Point, const DragData &d, DropAction a) {
        events.push_back(a == DropAction::Copy ? "dropped copy" : "dropped other");
        dropped = d;
        return true;
    };
    live.host->setCallbacks(callbacks);
    POINT start{20, 20}, end{120, 40};
    ClientToScreen(live.hwnd, &start);
    ClientToScreen(live.hwnd, &end);
    SetForegroundWindow(live.hwnd);
    SetCursorPos(start.x, start.y);
    const auto send = [](DWORD flags) {
        INPUT in{};
        in.type = INPUT_MOUSE;
        in.mi.dwFlags = flags;
        return SendInput(1, &in, sizeof(INPUT)) == 1;
    };
    if (!send(MOUSEEVENTF_LEFTDOWN))
        SKIP("no real mouse input");
    // (The hand that moves it: on a thread of its own while the drag's loop runs here.)
    std::thread hand([&] {
        std::this_thread::sleep_for(300ms);
        for (int step = 1; step <= 10; ++step) {
            SetCursorPos(start.x + (end.x - start.x) * step / 10, start.y + (end.y - start.y) * step / 10);
            INPUT move{};
            move.type = INPUT_MOUSE;
            move.mi.dwFlags = MOUSEEVENTF_MOVE;
            SendInput(1, &move, sizeof(INPUT));
            std::this_thread::sleep_for(40ms);
        }
        std::this_thread::sleep_for(200ms);
        INPUT up{};
        up.type = INPUT_MOUSE;
        up.mi.dwFlags = MOUSEEVENTF_LEFTUP;
        SendInput(1, &up, sizeof(INPUT));
    });
    // (The press reaches the window first, as a drag begins inside one: startDrag's path.)
    live.waitFor([] { return false; }, 100ms);
    DragData sent;
    sent.texts.push_back({"text/plain", u"Zażółć gęślą jaźń"});
    sent.files = {utf8Of(u"C:\\Notatki\\łąka.md")};
    const bool started = live.host->startDrag(sent, dropActions({DropAction::Copy, DropAction::Move}));
    hand.join();
    if (events.empty())
        SKIP("the mouse input reached no drag loop (no interactive desktop)");
    std::string seen;
    for (const std::string &e : events)
        seen += e + "; ";
    std::printf("      drag out: %s\n", seen.c_str());
    CHECK(started);
    CHECK(!events.empty() && events.front() == "entered");
    CHECK(std::find(events.begin(), events.end(), "moved") != events.end());
    CHECK(!events.empty() && events.back() == "dropped copy");
    CHECK(dropped.files == sent.files);
    CHECK(!dropped.texts.empty() && dropped.texts[0].second == u"Zażółć gęślą jaźń");
}

namespace {

// A picture encoded by WIC (PNG or JPEG) from straight RGBA pixels, with an EXIF Orientation when
// asked (JPEG) — the bytes a note's attachment would hold.
std::vector<std::uint8_t> encodedPicture(const GUID &container, int width, int height,
                                         const std::vector<std::uint8_t> &rgba, int orientation = 0)
{
    std::vector<std::uint8_t> out;
    IWICImagingFactory *factory = nullptr;
    CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory,
                                reinterpret_cast<void **>(&factory))))
        return out;
    IStream *stream = nullptr;
    CreateStreamOnHGlobal(nullptr, TRUE, &stream);
    IWICBitmapEncoder *encoder = nullptr;
    IWICBitmapFrameEncode *frame = nullptr;
    IPropertyBag2 *options = nullptr;
    factory->CreateEncoder(container, nullptr, &encoder);
    encoder->Initialize(stream, WICBitmapEncoderNoCache);
    encoder->CreateNewFrame(&frame, &options);
    frame->Initialize(options);
    frame->SetSize(UINT(width), UINT(height));
    WICPixelFormatGUID format = GUID_WICPixelFormat32bppRGBA;
    IWICBitmap *bitmap = nullptr;
    factory->CreateBitmapFromMemory(UINT(width), UINT(height), GUID_WICPixelFormat32bppRGBA, UINT(width * 4),
                                    UINT(rgba.size()), const_cast<BYTE *>(rgba.data()), &bitmap);
    frame->SetPixelFormat(&format);
    if (orientation) {
        IWICMetadataQueryWriter *writer = nullptr;
        if (SUCCEEDED(frame->GetMetadataQueryWriter(&writer))) {
            PROPVARIANT value;
            PropVariantInit(&value);
            value.vt = VT_UI2;
            value.uiVal = USHORT(orientation);
            writer->SetMetadataByName(L"/app1/ifd/{ushort=274}", &value);
            writer->Release();
        }
    }
    frame->WriteSource(bitmap, nullptr);
    frame->Commit();
    encoder->Commit();
    HGLOBAL memory = nullptr;
    GetHGlobalFromStream(stream, &memory);
    STATSTG stat{};
    stream->Stat(&stat, STATFLAG_NONAME);
    const auto *bytes = static_cast<const std::uint8_t *>(GlobalLock(memory));
    out.assign(bytes, bytes + stat.cbSize.QuadPart);
    GlobalUnlock(memory);
    for (IUnknown *u : std::initializer_list<IUnknown *>{bitmap, options, frame, encoder, stream, factory})
        if (u)
            u->Release();
    return out;
}

} // namespace

TEST(picturesDecodedByWic)
{
    auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
    if (!platform)
        SKIP("no window class");
    // 4 × 2: red, green, blue, half-transparent white; then black, white, grey, transparent.
    const std::vector<std::uint8_t> rgba = {255, 0, 0, 255, 0,   255, 0,   255, 0,   0,   255, 255, 255, 255, 255, 128,
                                            0,   0, 0, 255, 255, 255, 255, 255, 128, 128, 128, 255, 0,   0,   0,   0};
    const std::vector<std::uint8_t> png = encodedPicture(GUID_ContainerFormatPng, 4, 2, rgba);
    CHECK(!png.empty());
    const auto image = platform->decodeImage(png, 0);
    CHECK(image.has_value());
    if (image) {
        CHECK_EQ(image->width, 4);
        CHECK_EQ(image->height, 2);
        CHECK_EQ(image->pixels.size(), 32u);
        // Premultiplied: the half-transparent white is 128 × 128 / 255 ≈ 128 grey, alpha 128.
        const std::vector<std::uint8_t> first(image->pixels.begin(), image->pixels.begin() + 12);
        CHECK(first == (std::vector<std::uint8_t>{255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255}));
        CHECK(std::abs(int(image->pixels[12]) - 128) <= 1 && image->pixels[15] == 128);
        CHECK_EQ(int(image->pixels[31]), 0);
    }
    // Fitted: the longer side at most 2 (never enlarged at 100).
    const auto fitted = platform->decodeImage(png, 2); // (not "small": a macro of rpcndr.h)
    CHECK(fitted && fitted->width == 2 && fitted->height == 1);
    const auto same = platform->decodeImage(png, 100);
    CHECK(same && same->width == 4 && same->height == 2);
    // Broken or empty bytes: nothing.
    const std::vector<std::uint8_t> broken = {0x89, 'P', 'N', 'G', 1, 2, 3};
    CHECK(!platform->decodeImage(broken, 0));
    CHECK(!platform->decodeImage({}, 0));
    // From another thread at once (the picture cache's workers).
    std::optional<DecodedImage> fromWorker;
    std::thread worker([&] { fromWorker = platform->decodeImage(png, 0); });
    worker.join();
    CHECK(fromWorker && fromWorker->width == 4);
}

TEST(photoTurnedAsItsExifSays)
{
    // A phone's photo taken upright: stored 32 × 16 — its top half red, its bottom half blue — with
    // Orientation 6 (turn 90° clockwise): it stands 16 × 32, the stored top now its right half.
    // (Halves, not rows: JPEG blurs colour over 2 × 2 pixels.)
    auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
    if (!platform)
        SKIP("no window class");
    std::vector<std::uint8_t> rgba;
    for (int y = 0; y < 16; ++y)
        for (int x = 0; x < 32; ++x) {
            const bool top = y < 8;
            rgba.insert(rgba.end(), {std::uint8_t(top ? 250 : 5), 5, std::uint8_t(top ? 5 : 250), 255});
        }
    const std::vector<std::uint8_t> jpeg = encodedPicture(GUID_ContainerFormatJpeg, 32, 16, rgba, 6);
    const auto image = platform->decodeImage(jpeg, 0);
    CHECK(image.has_value());
    if (!image)
        return;
    if (image->width == 32)
        SKIP("this WIC wrote no EXIF Orientation (Wine's JPEG encoder)");
    CHECK_EQ(image->width, 16);
    CHECK_EQ(image->height, 32);
    const auto at = [&](int x, int y) { return &image->pixels[std::size_t(y * image->width + x) * 4]; };
    CHECK(at(13, 4)[0] > 200 && at(13, 27)[0] > 200); // the right half: red
    CHECK(at(2, 4)[2] > 200 && at(2, 27)[2] > 200);   // the left half: blue
    // Fitted after turning: the longer side (now the height) at most 8.
    const auto fitted = platform->decodeImage(jpeg, 8);
    CHECK(fitted && fitted->width == 4 && fitted->height == 8);
}

namespace {

// The answer to the file dialog this thread shows (a thread timer runs inside its modal loop): the
// dialog's OK or Cancel, as a person would press it.
UINT_PTR g_dialogAnswer = 0;
void CALLBACK answerDialog(HWND, UINT, UINT_PTR timer, DWORD)
{
    HWND dialog = nullptr;
    EnumThreadWindows(
            GetCurrentThreadId(),
            [](HWND hwnd, LPARAM found) -> BOOL {
                wchar_t name[16] = {};
                GetClassNameW(hwnd, name, 16);
                if (std::wstring(name) == L"#32770" && IsWindowVisible(hwnd)) {
                    *reinterpret_cast<HWND *>(found) = hwnd;
                    return FALSE;
                }
                return TRUE;
            },
            reinterpret_cast<LPARAM>(&dialog));
    if (!dialog)
        return;
    KillTimer(nullptr, timer);
    PostMessageW(dialog, WM_COMMAND, MAKEWPARAM(UINT(g_dialogAnswer), BN_CLICKED), 0);
}

} // namespace

TEST(filesPickedInTheSystemDialog)
{
    LiveWindow<Sample> live({240, 80});
    // Saving: the suggested name (a path: its folder, its name) taken with OK.
    wchar_t temp[MAX_PATH] = {};
    GetTempPathW(MAX_PATH, temp);
    const std::u16string folder = reinterpret_cast<const char16_t *>(temp);
    const std::u16string suggested = folder + u"notatka-zażółć.md";
    DeleteFileW(reinterpret_cast<LPCWSTR>(suggested.c_str()));
    std::optional<std::vector<std::string>> saved;
    FilePickRequest save;
    save.kind = FilePickRequest::Kind::SaveFile;
    save.title = u"Zapisz notatkę";
    save.mimeTypes = {u"text/markdown"};
    save.suggestedName = suggested;
    g_dialogAnswer = IDOK;
    SetTimer(nullptr, 0, 300, answerDialog);
    CHECK(live.platform->pickFiles(save, [&](std::vector<std::string> paths) { saved = std::move(paths); }));
    CHECK(!saved); // (never inside the call)
    CHECK(live.waitFor([&] { return saved.has_value(); }, 30s));
    if (saved) {
        CHECK_EQ(saved->size(), 1u);
        if (!saved->empty())
            CHECK(utf16Of(saved->front()).ends_with(u"notatka-zażółć.md"));
    }
    // Opening: cancelled, nothing.
    std::optional<std::vector<std::string>> opened;
    FilePickRequest open;
    open.kind = FilePickRequest::Kind::OpenFiles;
    open.mimeTypes = {u"image/*", u"application/pdf"};
    g_dialogAnswer = IDCANCEL;
    SetTimer(nullptr, 0, 300, answerDialog);
    CHECK(live.platform->pickFiles(open, [&](std::vector<std::string> paths) { opened = std::move(paths); }));
    CHECK(live.waitFor([&] { return opened.has_value(); }, 30s));
    CHECK(opened && opened->empty());
}

TEST(tasksAndTimers)
{
    auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
    if (!platform)
        SKIP("no window class");
    std::vector<int> ran;
    platform->post([&] { ran.push_back(1); });
    CHECK(ran.empty()); // (never inside post())
    const auto start = std::chrono::steady_clock::now();
    std::chrono::steady_clock::time_point fired;
    platform->postDelayed(40ms, [&] {
        ran.push_back(3);
        fired = std::chrono::steady_clock::now();
    });
    const TimerId cancelled = platform->postDelayed(20ms, [&] { ran.push_back(99); });
    platform->cancel(cancelled);
    std::atomic<bool> posted{false};
    std::thread other([&] {
        platform->post([&] {
            ran.push_back(2);
            posted = true;
        });
    });
    other.join();
    CHECK(platform->runUntil([&] { return ran.size() >= 3; }, 5s));
    CHECK(ran == (std::vector<int>{1, 2, 3}));
    CHECK(fired - start >= 40ms);
    platform->runUntil([] { return false; }, 50ms);
    CHECK_EQ(ran.size(), 3u);
}

TEST(timersUnderAnotherLoop)
{
    // A loop that is not the platform's — Qt's QEventDispatcherWin32 for the app's QtCore code, a
    // modal one (DoDragDrop, a dialog) — only gets and dispatches the thread's messages: posted tasks
    // and due timers run all the same.
    auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
    if (!platform)
        SKIP("no window class");
    std::vector<int> ran;
    const auto start = std::chrono::steady_clock::now();
    platform->post([&] { ran.push_back(1); });
    platform->postDelayed(60ms, [&] {
        ran.push_back(2);
        // (A timer set from a timer's task, under the same foreign loop.)
        platform->postDelayed(30ms, [&] { ran.push_back(3); });
    });
    const auto deadline = start + 3s;
    while (ran.size() < 3 && std::chrono::steady_clock::now() < deadline) {
        MsgWaitForMultipleObjects(0, nullptr, FALSE, 50, QS_ALLINPUT);
        MSG msg;
        while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    CHECK(ran == (std::vector<int>{1, 2, 3}));
    CHECK(std::chrono::steady_clock::now() - start >= 90ms);
}

TEST(lastWindowClosedQuitsAnotherLoop)
{
    // The app's entry runs Qt's loop: the last window closed posts WM_QUIT, which ends it (as the
    // platform's own run() ends) — asked for, so tests that open windows one after another keep
    // their loop.
    auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
    if (!platform)
        SKIP("no window class");
    platform->quitWhenAllClosed();
    auto first = platform->openWindow({u"Pierwsze", {200, 100}});
    auto second = platform->openWindow({u"Drugie", {200, 100}});
    const auto pumpUntilQuit = [](std::chrono::milliseconds most) {
        const auto deadline = std::chrono::steady_clock::now() + most;
        while (std::chrono::steady_clock::now() < deadline) {
            MsgWaitForMultipleObjects(0, nullptr, FALSE, 20, QS_ALLINPUT);
            MSG msg;
            while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
                if (msg.message == WM_QUIT)
                    return true;
                DispatchMessageW(&msg);
            }
        }
        return false;
    };
    SendMessageW(HWND(Win32Platform::handleOf(*first)), WM_CLOSE, 0, 0);
    CHECK(!pumpUntilQuit(200ms)); // (one still open)
    SendMessageW(HWND(Win32Platform::handleOf(*second)), WM_CLOSE, 0, 0);
    CHECK(pumpUntilQuit(2s));
}

TEST(clipboard)
{
    auto platform = std::shared_ptr<Win32Platform>(Win32Platform::create());
    if (!platform)
        SKIP("no window class");
    platform->writeClipboard(u"Zażółć gęślą jaźń 😀");
    CHECK(platform->readClipboard() == std::optional<std::u16string>(u"Zażółć gęślą jaźń 😀"));
    platform->writeClipboard(u"");
    CHECK(platform->readClipboard() == std::optional<std::u16string>(u""));
}

TEST(closeEndsTheLoop)
{
    LiveWindow<Sample> live({240, 80});
    bool closed = false;
    PostMessageW(live.hwnd, WM_CLOSE, 0, 0);
    live.platform->post([&] { closed = true; });
    CHECK_EQ(live.platform->run(), 0);
    CHECK(closed);
    CHECK(IsWindow(live.hwnd)); // (destroyed with its PlatformWindow, not by the close)
}

TEST(galleryWithoutQt)
{
#ifndef ATRAMENT_GALLERY_WIN32
    SKIP("atrament-gallery-win32 not built");
#else
    const std::string path = ATRAMENT_GALLERY_WIN32;
    // No Qt library: the program imports none (its PE import table), the system's user32 and gdi32.
    std::ifstream in(path, std::ios::binary);
    const std::string bytes{std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>()};
    const std::vector<std::string> dlls = importsOf(bytes);
    std::string listed;
    for (const std::string &dll : dlls)
        listed += dll + ' ';
    std::printf("      atrament-gallery-win32 imports: %s\n", listed.c_str());
    CHECK(std::find(dlls.begin(), dlls.end(), "user32.dll") != dlls.end());
    CHECK(std::find(dlls.begin(), dlls.end(), "gdi32.dll") != dlls.end());
    CHECK(std::none_of(dlls.begin(), dlls.end(), [](const std::string &dll) { return dll.rfind("qt", 0) == 0; }));
    for (const char *section : {"0", "1", "2", "3"}) {
        std::wstring command = L"\"" + std::wstring(path.begin(), path.end()) + L"\" --section "
                               + std::wstring(1, wchar_t(section[0])) + L" --quit-after-frames 1";
        STARTUPINFOW startup{};
        startup.cb = sizeof startup;
        PROCESS_INFORMATION process{};
        CHECK(CreateProcessW(nullptr, command.data(), nullptr, nullptr, FALSE, 0, nullptr, nullptr, &startup,
                             &process));
        if (!process.hProcess)
            continue;
        CHECK_EQ(WaitForSingleObject(process.hProcess, 60000), DWORD(WAIT_OBJECT_0));
        DWORD code = 1;
        GetExitCodeProcess(process.hProcess, &code);
        CHECK_EQ(code, DWORD(0));
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
#endif
}

int main(int argc, char **argv)
{
    return check::runAll(argc, argv);
}
