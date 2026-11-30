// Atrament in the browser (src/atrament/web; docs/ATRAMENT.md "M4, the browser"): the pure parts,
// natively — the DOM's key names as the Qt host's Keystrokes (Polish letters, AltGr, Ctrl on another
// layout), mouse buttons, wheel modes, cursors — WebInput, the page's events (mouse, finger, keys,
// the hidden textarea's composition and text, paste) delivered into a real TextInput on the test
// platform, and a window's accessibility tree as the page's hidden DOM.
#include "standalone.h"
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"
#include "web/webaccessibility.h"
#include "web/webinput.h"

#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QtTest>

using namespace brulion::atrament;
using namespace brulion::atrament::web;
using namespace Qt::StringLiterals;

namespace {

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

struct Form {
    Entity<TextInput> field;
    int clicks = 0;
    std::vector<MouseDownEvent> downs;
    explicit Form(Context<Form> &cx)
        : field(cx.newEntity<TextInput>(TextInputOptions{u"Szukaj", false, InputHandler::Purpose::Text, {}, {}}))
    { }
    AnyElement render(Window &, Context<Form> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(10)
                .textSize(16)
                .child(div().w(200).h(40).child(field))
                .child(div().id(u"button") // under the field: y 50 to 90
                               .w(100)
                               .h(40)
                               .onMouseDown(MouseButton::Left,
                                            cx.listener([](Form &f, const MouseDownEvent &e, Window &,
                                                           Context<Form> &) { f.downs.push_back(e); }))
                               .onClick(cx.listener(
                                       [](Form &f, const ClickEvent &, Window &, Context<Form> &) { ++f.clicks; })));
    }
};

// A small view for the hidden DOM: a heading, a button, a checkbox, a field.
struct Panel {
    Entity<TextInput> field;
    bool done = true;
    explicit Panel(Context<Panel> &cx)
        : field(cx.newEntity<TextInput>(TextInputOptions{u"Tytuł", false, InputHandler::Purpose::Text, {}, u"Tytuł"}))
    { }
    AnyElement render(Window &, Context<Panel> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(10)
                .textSize(16)
                .child(div().role(Role::Heading).ariaLevel(2).child(u"Zakupy\tna jutro"))
                .child(div().role(Role::ProgressBar)
                               .ariaLabel(u"Postęp\nsynchronizacji")
                               .ariaValue(u"40\\100")
                               .rangeValue(40.5f, 0, 100)
                               .h(4))
                .child(div().id(u"save")
                               .h(30)
                               .onClick(cx.listener([](Panel &, const ClickEvent &, Window &, Context<Panel> &) {}))
                               .child(u"Zapisz"))
                .child(div().id(u"done")
                               .h(30)
                               .checked(done)
                               .onClick(cx.listener([](Panel &p, const ClickEvent &, Window &, Context<Panel> &c) {
                                   p.done = !p.done;
                                   c.notify();
                               }))
                               .child(u"Zrobione"))
                .child(div().w(200).h(40).child(field));
    }
};

// One line of the DOM snapshot, split into its fields (escapes undone).
std::vector<std::u16string> fieldsOf(std::u16string_view line)
{
    std::vector<std::u16string> out(1);
    for (std::size_t i = 0; i < line.size(); ++i) {
        if (line[i] == u'\t') {
            out.emplace_back();
        } else if (line[i] == u'\\' && i + 1 < line.size()) {
            const char16_t e = line[++i];
            out.back() += e == u't' ? u'\t' : e == u'n' ? u'\n' : e;
        } else {
            out.back() += line[i];
        }
    }
    return out;
}

std::vector<std::vector<std::u16string>> snapshotRows(std::u16string_view snapshot)
{
    std::vector<std::vector<std::u16string>> rows;
    std::size_t start = 0;
    for (std::size_t i = 0; i < snapshot.size(); ++i)
        if (snapshot[i] == u'\n') {
            rows.push_back(fieldsOf(snapshot.substr(start, i - start)));
            start = i + 1;
        }
    return rows;
}

// The row of the node with `role` (ARIA) and `name`.
const std::vector<std::u16string> *rowOf(const std::vector<std::vector<std::u16string>> &rows, std::u16string_view role,
                                         std::u16string_view name)
{
    for (const auto &r : rows)
        if (r.size() == 14 && r[2] == role && r[12] == name)
            return &r;
    return nullptr;
}

// The page's events through WebInput into a window of the test platform, as the browser's
// platform delivers them.
struct Harness {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({300, 200});
    Entity<Form> form;
    WebInput input;
    std::optional<std::u16string> clipboard;
    Harness() : form(app.newEntity<Form>())
    {
        app.openWindow(tw, form);
        tw.settle();
        input.send = [this](const PlatformInput &in) {
            const bool handled = tw.simulateInput(in);
            tw.settle();
            return handled;
        };
        input.handler = [this] { return tw.inputHandler(); };
        input.setClipboard = [this](std::u16string_view text) {
            clipboard = std::u16string(text);
            platform->writeClipboard(text);
        };
    }
    void focusField()
    {
        input.mouse(MouseAction::Down, {20, 20}, 0, 1, 0, 1000);
        input.mouse(MouseAction::Up, {20, 20}, 0, 1, 0, 1010);
    }
    std::u16string text() { return form.read(app).field.read(app).text(); }
    std::optional<Range> marked() { return tw.inputHandler() ? tw.inputHandler()->markedRange() : std::nullopt; }
};

Keystroke key(std::u16string_view domKey, std::u16string_view code = u"", unsigned mask = 0)
{
    return keystrokeFromDom(domKey, code, modifiersFromMask(mask)).value_or(Keystroke{});
}

} // namespace

class TestAtramentWeb : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void namedKeys_data();
    void namedKeys();
    void lettersAndTheirText();
    void modifierOnlyKeysAreNone();
    void altGraphTypesItsLetter();
    void controlOnAnotherLayoutUsesTheKeyPosition();
    void buttons();
    void wheelModes();
    void cursors();
    void mouseClicksCountedByTheBrowser();
    void mouseMovesCarryThePressedButton();
    void fingerIsATouchPointer();
    void wheelAndKeyReleases();
    void keysTypeIntoTheFocusedField();
    void compositionMarksThenCommits();
    void compositionCancelledLeavesNothing();
    void androidTextAndBackspace();
    void pasteSetsTheClipboardThenPastes();
    void ariaRoles();
    void snapshotDescribesTheTree();
    void nodeIdsRoundTrip();
    void galleryFontsAndOptions();
    void mirrorIsTheTextAroundTheCaret();
    void mirrorEditsReplaceTheirRange();
    void mirrorCompositionOverAWord();
    void mirrorSentinelIsBackspace();
    void appearanceFromMediaQueries();
    void damageToPut();
    void touchpadPinchFromCtrlWheel();
    void twoFingersPinch();
    void fileInputFromAPickRequest();
    void decodedSizeAndPremultiplied();
    void dropEffectsFromTheDom_data();
    void dropEffectsFromTheDom();
    void dragTypesAndLines();
    void dragOverTheWindow();
    void dropTextsAndFiles();
    void dropRefusedOrLeft();
};

void TestAtramentWeb::namedKeys_data()
{
    QTest::addColumn<QString>("dom");
    QTest::addColumn<QString>("name");
    const std::pair<const char *, const char *> rows[] = {
            {"Enter", "enter"},    {"Escape", "escape"},
            {"Tab", "tab"},        {"Backspace", "backspace"},
            {"Delete", "delete"},  {"Insert", "insert"},
            {"Home", "home"},      {"End", "end"},
            {"PageUp", "pageup"},  {"PageDown", "pagedown"},
            {"ArrowLeft", "left"}, {"ArrowRight", "right"},
            {"ArrowUp", "up"},     {"ArrowDown", "down"},
            {" ", "space"},        {"ContextMenu", "menu"},
            {"F1", "f1"},          {"F5", "f5"},
            {"F12", "f12"},        {"F24", "f24"},
    };
    for (const auto &[dom, name] : rows)
        QTest::newRow(dom) << QString::fromUtf8(dom) << QString::fromUtf8(name);
}

void TestAtramentWeb::namedKeys()
{
    QFETCH(QString, dom);
    QFETCH(QString, name);
    const std::u16string d(reinterpret_cast<const char16_t *>(dom.utf16()), std::size_t(dom.size()));
    const Keystroke k = key(d);
    QCOMPARE(str(k.key), name);
    // Only the space types something of these.
    QCOMPARE(str(k.keyChar), name == u"space"_s ? u" "_s : QString());
    QCOMPARE(str(key(d, u"", ModCtrl | ModShift).key), name);
    QVERIFY(key(d, u"", ModCtrl).modifiers.control);
}

void TestAtramentWeb::lettersAndTheirText()
{
    QCOMPARE(str(key(u"a", u"KeyA").key), u"a"_s);
    QCOMPARE(str(key(u"a", u"KeyA").keyChar), u"a"_s);
    // Shift: the key's name lower-case, its text as typed.
    const Keystroke shifted = key(u"A", u"KeyA", ModShift);
    QCOMPARE(str(shifted.key), u"a"_s);
    QCOMPARE(str(shifted.keyChar), u"A"_s);
    QVERIFY(shifted.modifiers.shift);
    QCOMPARE(str(key(u"Ż", u"KeyZ", ModShift).key), u"ż"_s);
    QCOMPARE(str(key(u"Ł", u"KeyL", ModShift).key), u"ł"_s);
    QCOMPARE(str(key(u"Ó", u"KeyO", ModShift).key), u"ó"_s);
    QCOMPARE(str(key(u"Я").key), u"я"_s);
    QCOMPARE(str(key(u"Ё").key), u"ё"_s);
    QCOMPARE(str(key(u"Ω").key), u"ω"_s);
    QCOMPARE(str(key(u"Ą", u"KeyA", ModShift).key), u"ą"_s);
    QCOMPARE(str(key(u"Ń", u"KeyN", ModShift).key), u"ń"_s);
    // The edges of the ranges: Latin Extended-A (pairs even–odd, then odd–even from Ĺ to ň and from
    // Ź), Cyrillic (Ѐ–Џ and А–Я), Greek.
    const std::pair<const char16_t *, const char16_t *> pairs[] = {
            {u"Ā", u"ā"}, {u"Ĺ", u"ĺ"}, {u"Ň", u"ň"}, {u"Ŋ", u"ŋ"}, {u"Ź", u"ź"}, {u"Ž", u"ž"}, {u"Ѐ", u"ѐ"},
            {u"Џ", u"џ"}, {u"А", u"а"}, {u"Α", u"α"}, {u"Ϋ", u"ϋ"}, {u"À", u"à"}, {u"Þ", u"þ"}, {u"Z", u"z"},
    };
    for (const auto &[upper, lower] : pairs)
        QCOMPARE(str(key(upper, u"", ModShift).key), str(lower));
    // Lower-case letters and letters without a pair stay as they are.
    for (const char16_t *same : {u"ą", u"ł", u"ż", u"ň", u"ž", u"ſ", u"ĸ", u"ŉ", u"İ", u"ß", u"×", u"€", u"z", u"ϊ"})
        QCOMPARE(str(key(same).key), str(same));
    QCOMPARE(str(key(u"?", u"Slash", ModShift).keyChar), u"?"_s);
    QCOMPARE(str(key(u"-", u"Minus").key), u"-"_s);
    // An emoji (two code units) is one key.
    QCOMPARE(str(key(u"😀").keyChar), u"😀"_s);
    // Ctrl and Super type nothing.
    QCOMPARE(str(key(u"s", u"KeyS", ModCtrl).keyChar), QString());
    QCOMPARE(str(key(u"s", u"KeyS", ModMeta).keyChar), QString());
    QVERIFY(key(u"s", u"KeyS", ModMeta).modifiers.platform);
    QCOMPARE(key(u"s", u"KeyS", ModCtrl).toString(), std::u16string(u"ctrl-s"));
    // Alt alone still names the key.
    QCOMPARE(key(u"x", u"KeyX", ModAlt).toString(), std::u16string(u"alt-x"));
}

void TestAtramentWeb::modifierOnlyKeysAreNone()
{
    for (const char16_t *k : {u"Shift", u"Control", u"Alt", u"Meta", u"AltGraph", u"CapsLock", u"Dead", u"Process",
                              u"Unidentified", u"", u"F123", u"Fn"})
        QVERIFY2(!keystrokeFromDom(k, u"", {}), qPrintable(str(k)));
}

void TestAtramentWeb::altGraphTypesItsLetter()
{
    // The Polish layout: AltGr+a is ą. Windows browsers report AltGr as Ctrl+Alt with AltGraph on:
    // that is a letter, no shortcut.
    const Keystroke k = key(u"ą", u"KeyA", ModCtrl | ModAlt | ModAltGraph);
    QCOMPARE(str(k.key), u"ą"_s);
    QCOMPARE(str(k.keyChar), u"ą"_s);
    QVERIFY(!k.modifiers.control);
    QVERIFY(!k.modifiers.alt);
    const Keystroke upper = key(u"Ę", u"KeyE", ModAltGraph | ModShift);
    QCOMPARE(str(upper.key), u"ę"_s);
    QCOMPARE(str(upper.keyChar), u"Ę"_s);
}

void TestAtramentWeb::controlOnAnotherLayoutUsesTheKeyPosition()
{
    // Ctrl+C on a Russian layout gives key "с": the shortcut is still ctrl-c.
    QCOMPARE(key(u"с", u"KeyC", ModCtrl).toString(), std::u16string(u"ctrl-c"));
    QCOMPARE(key(u"ą", u"KeyA", ModCtrl).toString(), std::u16string(u"ctrl-a"));
    QCOMPARE(key(u"1", u"Digit1", ModCtrl).toString(), std::u16string(u"ctrl-1"));
    // A layout whose letters are other ASCII letters keeps its letters: Ctrl+Z on a German keyboard is
    // key "z" at the position of KeyY.
    QCOMPARE(key(u"z", u"KeyY", ModCtrl).toString(), std::u16string(u"ctrl-z"));
    QCOMPARE(key(u"y", u"KeyZ", ModCtrl).toString(), std::u16string(u"ctrl-y"));
    // AZERTY's digit row types symbols: Ctrl on it is still the digit.
    QCOMPARE(key(u"&", u"Digit1", ModCtrl).toString(), std::u16string(u"ctrl-1"));
    QCOMPARE(key(u"é", u"Digit2", ModCtrl | ModShift).toString(), std::u16string(u"ctrl-shift-2"));
    QCOMPARE(key(u"à", u"Digit0", ModCtrl).toString(), std::u16string(u"ctrl-0"));
    QCOMPARE(key(u"ç", u"Digit9", ModCtrl).toString(), std::u16string(u"ctrl-9"));
    QCOMPARE(key(u"0", u"Digit0", ModCtrl).toString(), std::u16string(u"ctrl-0"));
    QCOMPARE(key(u"9", u"Numpad9", ModCtrl).toString(), std::u16string(u"ctrl-9"));
    // A key with no letter position keeps its own name.
    QCOMPARE(key(u"ö", u"Semicolon", ModCtrl).toString(), std::u16string(u"ctrl-ö"));
}

void TestAtramentWeb::buttons()
{
    QCOMPARE(buttonFromDom(0), std::optional(MouseButton::Left));
    QCOMPARE(buttonFromDom(1), std::optional(MouseButton::Middle));
    QCOMPARE(buttonFromDom(2), std::optional(MouseButton::Right));
    QCOMPARE(buttonFromDom(3), std::optional(MouseButton::Back));
    QCOMPARE(buttonFromDom(4), std::optional(MouseButton::Forward));
    QCOMPARE(buttonFromDom(5), std::optional<MouseButton>());
    QCOMPARE(buttonFromDom(-1), std::optional<MouseButton>());
}

void TestAtramentWeb::wheelModes()
{
    const Size viewport{300, 200};
    // DOM_DELTA_PIXEL: CSS px as they are; DOM_DELTA_LINE: 40 px a line; DOM_DELTA_PAGE: the view.
    QCOMPARE(wheelDelta(3, 120, 0, viewport), (Point{3, 120}));
    QCOMPARE(wheelDelta(2, 3, 1, viewport), (Point{80, 120}));
    QCOMPARE(wheelDelta(-1, 1, 2, viewport), (Point{-300, 200}));
    // A mode the DOM does not have: nothing.
    QCOMPARE(wheelDelta(5, 5, 7, viewport), (Point{0, 0}));
}

void TestAtramentWeb::cursors()
{
    QCOMPARE(cssCursor(CursorStyle::Arrow), std::string_view("default"));
    QCOMPARE(cssCursor(CursorStyle::IBeam), std::string_view("text"));
    QCOMPARE(cssCursor(CursorStyle::PointingHand), std::string_view("pointer"));
    QCOMPARE(cssCursor(CursorStyle::ResizeLeftRight), std::string_view("ew-resize"));
    QCOMPARE(cssCursor(CursorStyle::ResizeColumn), std::string_view("col-resize"));
    QCOMPARE(cssCursor(CursorStyle::NotAllowed), std::string_view("not-allowed"));
    QCOMPARE(cssCursor(CursorStyle::None), std::string_view("none"));
    QCOMPARE(cssCursor(CursorStyle::ClosedHand), std::string_view("grabbing"));
    QCOMPARE(cssCursor(CursorStyle(200)), std::string_view("default")); // none of ours
}

void TestAtramentWeb::mouseClicksCountedByTheBrowser()
{
    Harness h;
    // mousedown's `detail` is the browser's click count.
    QVERIFY(h.input.mouse(MouseAction::Down, {30, 70}, 0, 1, 0, 100));
    h.input.mouse(MouseAction::Up, {30, 70}, 0, 1, 0, 110);
    h.input.mouse(MouseAction::Down, {30, 70}, 0, 2, ModShift, 200);
    h.input.mouse(MouseAction::Up, {30, 70}, 0, 2, ModShift, 210);
    const Form &f = h.form.read(h.app);
    QCOMPARE(f.downs.size(), std::size_t(2));
    QCOMPARE(f.downs[0].clickCount, 1);
    QCOMPARE(f.downs[1].clickCount, 2);
    QVERIFY(f.downs[1].modifiers.shift);
    QCOMPARE(f.downs[1].time, EventTime(200));
    QCOMPARE(f.downs[0].pointer, PointerKind::Mouse);
    QCOMPARE(f.clicks, 2);
    // A button the platform has no name for is not sent.
    QVERIFY(!h.input.mouse(MouseAction::Down, {30, 70}, 9, 1, 0, 300));
    QVERIFY(!h.input.mouse(MouseAction::Up, {30, 70}, 9, 1, 0, 310));
    QCOMPARE(h.form.read(h.app).downs.size(), std::size_t(2));
    // A script's click (detail 0) is one click.
    h.input.mouse(MouseAction::Down, {30, 70}, 0, 0, 0, 400);
    h.input.mouse(MouseAction::Up, {30, 70}, 0, 0, 0, 410);
    QCOMPARE(h.form.read(h.app).downs.back().clickCount, 1);
    QCOMPARE(h.form.read(h.app).clicks, 3);
}

void TestAtramentWeb::mouseMovesCarryThePressedButton()
{
    Harness h;
    std::vector<PlatformInput> seen;
    h.input.send = [&](const PlatformInput &in) {
        seen.push_back(in);
        return true;
    };
    h.input.mouse(MouseAction::Move, {5, 5}, 0, 0, 0, 1);
    h.input.mouse(MouseAction::Down, {5, 5}, 2, 1, 0, 2);
    h.input.mouse(MouseAction::Move, {9, 9}, 2, 0, 0, 3);
    h.input.mouse(MouseAction::Up, {9, 9}, 2, 1, 0, 4);
    h.input.mouse(MouseAction::Move, {12, 9}, 0, 0, 0, 5);
    h.input.mouse(MouseAction::Leave, {12, 9}, 0, 0, 0, 6);
    QCOMPARE(seen.size(), std::size_t(6));
    QCOMPARE(std::get<MouseMoveEvent>(seen[0]).pressedButton, std::optional<MouseButton>());
    QCOMPARE(std::get<MouseMoveEvent>(seen[2]).pressedButton, std::optional(MouseButton::Right));
    QCOMPARE(std::get<MouseMoveEvent>(seen[4]).pressedButton, std::optional<MouseButton>());
    QVERIFY(std::holds_alternative<MouseExitEvent>(seen[5]));
    QCOMPARE(h.input.pointer(), (Point{12, 9}));
}

void TestAtramentWeb::fingerIsATouchPointer()
{
    Harness h;
    std::vector<PlatformInput> seen;
    h.input.send = [&](const PlatformInput &in) {
        seen.push_back(in);
        return true;
    };
    h.input.touch(TouchAction::Start, {40, 50}, 10);
    h.input.touch(TouchAction::Move, {40, 30}, 26);
    h.input.touch(TouchAction::End, {40, 20}, 42);
    h.input.touch(TouchAction::Start, {40, 50}, 100);
    h.input.touch(TouchAction::Cancel, {40, 50}, 110);
    QCOMPARE(seen.size(), std::size_t(5));
    const auto &down = std::get<MouseDownEvent>(seen[0]);
    QCOMPARE(down.pointer, PointerKind::Touch);
    QCOMPARE(down.time, EventTime(10));
    const auto &move = std::get<MouseMoveEvent>(seen[1]);
    QCOMPARE(move.pressedButton, std::optional(MouseButton::Left));
    QCOMPARE(move.pointer, PointerKind::Touch);
    QVERIFY(!std::get<MouseUpEvent>(seen[2]).cancelled);
    QCOMPARE(std::get<MouseUpEvent>(seen[2]).pointer, PointerKind::Touch);
    QVERIFY(std::get<MouseUpEvent>(seen[4]).cancelled);
}

void TestAtramentWeb::wheelAndKeyReleases()
{
    Harness h;
    std::vector<PlatformInput> seen;
    h.input.send = [&](const PlatformInput &in) {
        seen.push_back(in);
        return true;
    };
    QVERIFY(h.input.wheel({50, 60}, 0, 3, 1, ModShift, {300, 200}));
    QVERIFY(h.input.key(false, u"a", u"KeyA", 0, false));
    h.input.deleteBackward();
    h.input.paste(u"x");
    QCOMPARE(seen.size(), std::size_t(6));
    const auto &w = std::get<ScrollWheelEvent>(seen[0]);
    QCOMPARE(w.position, (Point{50, 60}));
    QCOMPARE(w.delta, (Point{0, 120}));
    QVERIFY(w.modifiers.shift);
    QCOMPARE(h.input.pointer(), (Point{50, 60}));
    QCOMPARE(std::get<KeyUpEvent>(seen[1]).keystroke.toString(), std::u16string(u"a"));
    // Android's Backspace and a paste: a press and a release each, never a repeat.
    QCOMPARE(std::get<KeyDownEvent>(seen[2]).keystroke.toString(), std::u16string(u"backspace"));
    QVERIFY(!std::get<KeyDownEvent>(seen[2]).isRepeat);
    QCOMPARE(std::get<KeyUpEvent>(seen[3]).keystroke.toString(), std::u16string(u"backspace"));
    QCOMPARE(std::get<KeyDownEvent>(seen[4]).keystroke.toString(), std::u16string(u"ctrl-v"));
    QVERIFY(!std::get<KeyDownEvent>(seen[4]).isRepeat);
    QCOMPARE(std::get<KeyUpEvent>(seen[5]).keystroke.toString(), std::u16string(u"ctrl-v"));
    // A held key repeats.
    h.input.key(true, u"a", u"KeyA", 0, true);
    QVERIFY(std::get<KeyDownEvent>(seen.back()).isRepeat);
    // A modifier pressed alone: its new modifiers; a dead key with them unchanged: nothing.
    seen.clear();
    QVERIFY(!h.input.key(true, u"Control", u"ControlLeft", ModCtrl, false));
    QCOMPARE(seen.size(), std::size_t(1));
    QVERIFY(std::get<ModifiersChangedEvent>(seen[0]).modifiers.control);
    QVERIFY(!h.input.key(true, u"Dead", u"Quote", ModCtrl, false));
    QCOMPARE(seen.size(), std::size_t(1));
}

void TestAtramentWeb::keysTypeIntoTheFocusedField()
{
    Harness h;
    h.focusField();
    QVERIFY(h.tw.inputHandler());
    for (const char16_t *k : {u"Z", u"a", u"ż"})
        QVERIFY(h.input.key(true, k, u"", k == std::u16string_view(u"Z") ? ModShift : 0, false));
    QCOMPARE(h.text(), std::u16string(u"Zaż"));
    QVERIFY(h.input.key(true, u"Backspace", u"Backspace", 0, false));
    QCOMPARE(h.text(), std::u16string(u"Za"));
    // A modifier alone changes the modifiers, nothing else.
    QVERIFY(!h.input.key(true, u"Shift", u"ShiftLeft", ModShift, false));
    QVERIFY(h.input.modifiers().shift);
    h.input.key(false, u"Shift", u"ShiftLeft", 0, false);
    QVERIFY(!h.input.modifiers().shift);
    // A key the input method has (Process, 229): not ours.
    QVERIFY(!h.input.key(true, u"Process", u"KeyA", 0, false));
    QCOMPARE(h.text(), std::u16string(u"Za"));
}

void TestAtramentWeb::compositionMarksThenCommits()
{
    Harness h;
    h.focusField();
    h.input.commit(u"Ala ");
    // compositionupdate's text, the textarea holding it at the caret: marked in the field.
    TextMirror m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" Ala z", 6, 6, std::u16string_view(u"z"));
    h.input.mirrorEdited(TextMirror{-1, u" Ala z", 6, 6}, u" Ala ża", 7, 7, std::u16string_view(u"ża"));
    QCOMPARE(h.text(), std::u16string(u"Ala ża"));
    QCOMPARE(h.marked(), std::optional(Range{4, 6}));
    // compositionend: committed where it was.
    h.input.commit(u"żaba");
    QCOMPARE(h.text(), std::u16string(u"Ala żaba"));
    QCOMPARE(h.marked(), std::optional<Range>());
    QCOMPARE(h.tw.inputHandler()->selection()->focus, 8);
}

void TestAtramentWeb::compositionCancelledLeavesNothing()
{
    Harness h;
    h.focusField();
    const TextMirror m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" gęś", 4, 4, std::u16string_view(u"gęś"));
    QCOMPARE(h.marked(), std::optional(Range{0, 3}));
    h.input.commit(u"");
    QCOMPARE(h.text(), std::u16string());
    QCOMPARE(h.marked(), std::optional<Range>());
    // With no field focused, nothing breaks and nothing is typed.
    Harness none;
    none.input.mirrorEdited(TextMirror{}, u"x", 1, 1, std::u16string_view(u"x"));
    none.input.mirrorEdited(TextMirror{}, u"x", 1, 1, std::nullopt);
    none.input.commit(u"x");
    QVERIFY(!none.input.deleteBackward());
    QCOMPARE(none.text(), std::u16string());
}

void TestAtramentWeb::androidTextAndBackspace()
{
    Harness h;
    h.focusField();
    // Gboard in Chrome: keydown 229, then `input` events the mirror turns into the field's edits.
    TextMirror m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" Zażółć", 7, 7, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"Zażółć"));
    m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" Zażół", 6, 6, std::nullopt); // deleteContentBackward
    QCOMPARE(h.text(), std::u16string(u"Zażół"));
}

void TestAtramentWeb::pasteSetsTheClipboardThenPastes()
{
    Harness h;
    h.focusField();
    // The page's `paste` event: its text becomes the platform's clipboard, then ctrl-v reads it.
    QVERIFY(h.input.paste(u"gęślą jaźń"));
    QCOMPARE(h.clipboard, std::optional<std::u16string>(u"gęślą jaźń"));
    // The clipboard set before the keystroke: the field pasted the new text.
    QCOMPARE(h.text(), std::u16string(u"gęślą jaźń"));
}

void TestAtramentWeb::ariaRoles()
{
    QCOMPARE(ariaRole(Role::Button), std::string_view("button"));
    QCOMPARE(ariaRole(Role::CheckBox), std::string_view("checkbox"));
    QCOMPARE(ariaRole(Role::Switch), std::string_view("switch"));
    QCOMPARE(ariaRole(Role::Heading), std::string_view("heading"));
    QCOMPARE(ariaRole(Role::TextInput), std::string_view("textbox"));
    QCOMPARE(ariaRole(Role::TabList), std::string_view("tablist"));
    QCOMPARE(ariaRole(Role::Slider), std::string_view("slider"));
    QCOMPARE(ariaRole(Role::ColumnHeader), std::string_view("columnheader"));
    QCOMPARE(ariaRole(Role::Image), std::string_view("img"));
    // Static text is the text itself; a node without a role of its own has none.
    QCOMPARE(ariaRole(Role::Text), std::string_view());
    QCOMPARE(ariaRole(Role::None), std::string_view());
}

void TestAtramentWeb::snapshotDescribesTheTree()
{
    auto platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({300, 200});
    Entity<Panel> panel = app.newEntity<Panel>();
    Window &w = app.openWindow(tw, panel);
    w.setAccessibilityEnabled(true);
    tw.settle();
    const auto rows = snapshotRows(domSnapshot(w.accessibilityTree()));
    QCOMPARE(rows.size(), w.accessibilityTree().size());
    // The root first, with no parent; every other node's parent is a row before it.
    QCOMPARE(rows.front()[1], std::u16string());
    for (std::size_t i = 1; i < rows.size(); ++i) {
        const std::u16string &parent = rows[i][1];
        QVERIFY(std::any_of(rows.begin(), rows.begin() + std::ptrdiff_t(i),
                            [&](const auto &r) { return r[0] == parent; }));
    }
    const auto *heading = rowOf(rows, u"heading", u"Zakupy\tna jutro"); // a tab in a name survives
    QVERIFY(heading);
    QCOMPARE((*heading)[8], std::u16string(u"2"));
    const auto *save = rowOf(rows, u"button", u"Zapisz");
    QVERIFY(save);
    const auto *done = rowOf(rows, u"checkbox", u"Zrobione");
    QVERIFY(done);
    QVERIFY((*done)[3].find(u'C') != std::u16string::npos); // checked
    // Bounds in window px.
    QVERIFY((*save)[6] != u"0" && (*save)[7] == u"30");
    const auto *field = rowOf(rows, u"textbox", u"Tytuł");
    QVERIFY(field);
    QVERIFY((*field)[3].find(u't') != std::u16string::npos);                       // editable
    QVERIFY((*field)[3].find(u'f') != std::u16string::npos);                       // focusable
    QCOMPARE((*field)[13], std::u16string());                                      // its text: none yet
    const auto *progress = rowOf(rows, u"progressbar", u"Postęp\nsynchronizacji"); // a newline survives
    QVERIFY(progress);
    QCOMPARE((*progress)[13], std::u16string(u"40\\100")); // and a backslash
    QVERIFY((*progress)[3].find(u'r') != std::u16string::npos);
    QCOMPARE((*progress)[9], std::u16string(u"40.5"));
    QCOMPARE((*progress)[10], std::u16string(u"0"));
    QCOMPARE((*progress)[11], std::u16string(u"100"));
    QCOMPARE((*save)[9], std::u16string()); // no range: no numbers

    // A field's text is its value.
    panel.read(app).field.update(app, [](TextInput &t, Context<TextInput> &c) { t.setText(u"Mleko\tchleb", c); });
    tw.settle();
    const auto typed = snapshotRows(domSnapshot(w.accessibilityTree()));
    QVERIFY(rowOf(typed, u"textbox", u"Tytuł"));
    QCOMPARE((*rowOf(typed, u"textbox", u"Tytuł"))[13], std::u16string(u"Mleko\tchleb"));

    // A click from the screen reader reaches the checkbox: unchecked in the next snapshot.
    const std::optional<AccessNodeId> id = nodeIdFromDom((*done)[0]);
    QVERIFY(id);
    QVERIFY(w.performAccessibilityAction(*id, AccessibilityAction::Click));
    tw.settle();
    const auto after = snapshotRows(domSnapshot(w.accessibilityTree()));
    const auto *undone = rowOf(after, u"checkbox", u"Zrobione");
    QVERIFY(undone);
    QCOMPARE((*undone)[0], (*done)[0]); // the same node
    QVERIFY((*undone)[3].find(u'C') == std::u16string::npos);
    // With accessibility off there is nothing.
    w.setAccessibilityEnabled(false);
    tw.settle();
    QCOMPARE(domSnapshot(w.accessibilityTree()), std::u16string());
}

void TestAtramentWeb::nodeIdsRoundTrip()
{
    for (const AccessNodeId id : {AccessNodeId(1), AccessNodeId(0xdeadbeefcafe1234ull), ~AccessNodeId(0)})
        QCOMPARE(nodeIdFromDom(domNodeId(id)), std::optional(id));
    QCOMPARE(nodeIdFromDom(u""), std::optional<AccessNodeId>());
    QCOMPARE(nodeIdFromDom(u"xyz"), std::optional<AccessNodeId>());
    QCOMPARE(nodeIdFromDom(u"0"), std::optional<AccessNodeId>());
    QCOMPARE(nodeIdFromDom(u"10000000000000000"), std::optional<AccessNodeId>()); // 17 digits
    QCOMPARE(nodeIdFromDom(u"1g"), std::optional<AccessNodeId>());
    // Not ASCII: a character whose low byte is a hex digit (U+0131, U+0661) is no digit.
    QCOMPARE(nodeIdFromDom(u"\u0131"), std::optional<AccessNodeId>());
    QCOMPARE(nodeIdFromDom(u"a\u0661"), std::optional<AccessNodeId>());
}

// (The gallery's Qt-free programs, atrament-gallery-web among them: their fonts and options.)
void TestAtramentWeb::galleryFontsAndOptions()
{
    const auto fonts = gallery::loadFonts(BRULION_SOURCE_DIR "/assets/fonts");
    QVERIFY(fonts->match(u"Brulion Inter") != kNoFace); // assets/fonts/ui
    QVERIFY(fonts->match(u"Brulion Literata") != kNoFace);
    QVERIFY(fonts->match(u"Brulion Emoji") != kNoFace); // beside it
    QVERIFY(fonts->faceFor(U'😀', fonts->match(u"Brulion Inter")) == fonts->match(u"Brulion Emoji"));
    QCOMPARE(gallery::loadFonts("/nonexistent-atrament-fonts")->faceCount(), std::size_t(0));
    QCOMPARE(gallery::loadFonts(BRULION_SOURCE_DIR "/assets/fonts/ui/OFL-Inter.txt")->faceCount(), std::size_t(0));
    // Only .ttf and .otf files: a font under another name and a folder named like one are not read.
    QTemporaryDir dir;
    QVERIFY(QFile::copy(QStringLiteral(BRULION_SOURCE_DIR "/assets/fonts/BrulionMath.otf"),
                                       dir.filePath(u"math.bin"_s)));
    QVERIFY(QDir(dir.path()).mkdir(u"folder.ttf"_s));
    QCOMPARE(gallery::loadFonts(dir.path().toStdString().c_str())->faceCount(), std::size_t(0));
    QVERIFY(QFile::copy(QStringLiteral(BRULION_SOURCE_DIR "/assets/fonts/BrulionMath.otf"),
                                       dir.filePath(u"math.otf"_s)));
    QCOMPARE(gallery::loadFonts(dir.path().toStdString().c_str())->faceCount(), std::size_t(1));

    // (As a program gets them: argv[argc] is null.)
    char program[] = "gallery", section[] = "--section", two[] = "2", last[] = "--frames";
    char *argv[] = {program, section, two, last, nullptr};
    QCOMPARE(gallery::optionValue(4, argv, "--section", 0), 2);
    QCOMPARE(gallery::optionValue(4, argv, "--frames", 7), 7); // no value after it
    QCOMPARE(gallery::optionValue(4, argv, "--other", 5), 5);
    QCOMPARE(gallery::optionValue(1, argv, "--section", 1), 1);
}

// The hidden textarea mirrors the field around its caret (what Gboard reads for autocorrect and
// suggestions); its edits come back as the field's ranges.
void TestAtramentWeb::mirrorIsTheTextAroundTheCaret()
{
    Harness h;
    h.focusField();
    h.input.commit(u"Zażółć gęślą jaźń");
    h.tw.inputHandler()->setSelection({6, 6});
    TextMirror m = h.input.mirror(4);
    // Up to 4 code units on each side, the caret inside (the field's start not in it: no sentinel).
    QCOMPARE(m.text, std::u16string(u"żółć gęś"));
    QCOMPARE(m.base, 2);
    QCOMPARE(m.anchor, 4);
    QCOMPARE(m.focus, 4);
    h.tw.inputHandler()->setSelection({0, 0});
    m = h.input.mirror(4);
    QCOMPARE(m.text, std::u16string(u" Zażó"));
    QCOMPARE(m.base, -1); // a sentinel space before the field's start: a Backspace there is an edit
    QCOMPARE(m.focus, 1);
    // A selection mirrors as one.
    h.tw.inputHandler()->setSelection({7, 12});
    m = h.input.mirror(100);
    QCOMPARE(m.text, std::u16string(u" Zażółć gęślą jaźń"));
    QCOMPARE(m.anchor, 8);
    QCOMPARE(m.focus, 13);
    // No field: nothing.
    Harness none;
    QCOMPARE(none.input.mirror(4).text, std::u16string());
}

void TestAtramentWeb::mirrorEditsReplaceTheirRange()
{
    Harness h;
    h.focusField();
    h.input.commit(u"Ala ma kot ");
    TextMirror m = h.input.mirror(100);
    // An autocorrect: "kot" → "kota" (Gboard's insertReplacementText), the caret after the space.
    h.input.mirrorEdited(m, u" Ala ma kota ", 13, 13, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"Ala ma kota "));
    QCOMPARE(h.tw.inputHandler()->selection()->focus, 12);
    // A word deleted backwards (deleteWordBackward): "kota " → "".
    m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" Ala ma ", 8, 8, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"Ala ma "));
    // The same letter again ("ma" → "maa"): the edit is one letter, inserted after the others.
    h.input.commit(u"ma");
    m = h.input.mirror(100);
    h.input.mirrorEdited(m, m.text + u"a", int(m.text.size()) + 1, int(m.text.size()) + 1, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"Ala ma maa"));
    // The first letter deleted: the caret at the field's very start.
    h.tw.inputHandler()->setSelection({1, 1});
    m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" la ma maa", 1, 1, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"la ma maa"));
    QCOMPARE(*h.tw.inputHandler()->selection(), (InputHandler::Selection{0, 0}));
    // A mirror from the field's middle (no sentinel): its first letter is the field's, no Backspace.
    h.tw.inputHandler()->setSelection({3, 3});
    m = h.input.mirror(2);
    QCOMPARE(m.base, 1);
    QCOMPARE(m.text, std::u16string(u"a ma"));
    h.input.mirrorEdited(m, u"A ma", 1, 1, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"lA ma maa"));
    h.input.commit(u"");
    // Nothing changed: nothing happens.
    m = h.input.mirror(100);
    h.input.mirrorEdited(m, m.text, m.focus, m.focus, std::nullopt);
    QCOMPARE(h.text(), std::u16string(u"lA ma maa"));
}

void TestAtramentWeb::mirrorCompositionOverAWord()
{
    Harness h;
    h.focusField();
    h.input.commit(u"Mam kot");
    // Gboard makes the word before the caret its composition and extends it: "kot" → "kota".
    TextMirror m = h.input.mirror(100);
    h.input.mirrorEdited(m, u" Mam kota", 9, 9, std::u16string_view(u"kota"));
    QCOMPARE(h.text(), std::u16string(u"Mam kota"));
    QCOMPARE(h.marked(), std::optional(Range{4, 8}));
    // It goes on composing in the field ("kotał" — the mirror as the textarea now holds it).
    m = TextMirror{-1, u" Mam kota", 9, 9};
    h.input.mirrorEdited(m, u" Mam kotał", 10, 10, std::u16string_view(u"kotał"));
    QCOMPARE(h.text(), std::u16string(u"Mam kotał"));
    QCOMPARE(h.marked(), std::optional(Range{4, 9}));
    // A new word composed at the caret after a space.
    h.input.commit(u"kotał");
    h.input.commit(u" ");
    m = h.input.mirror(100);
    h.input.mirrorEdited(m, m.text + u"ż", int(m.text.size()) + 1, int(m.text.size()) + 1, std::u16string_view(u"ż"));
    QCOMPARE(h.text(), std::u16string(u"Mam kotał ż"));
    QCOMPARE(h.marked(), std::optional(Range{10, 11}));
}

void TestAtramentWeb::mirrorSentinelIsBackspace()
{
    Harness h;
    std::vector<std::u16string> keys;
    h.focusField();
    h.input.commit(u"ab");
    h.tw.inputHandler()->setSelection({0, 0});
    const auto send = h.input.send;
    h.input.send = [&](const PlatformInput &in) {
        if (const auto *k = std::get_if<KeyDownEvent>(&in))
            keys.push_back(k->keystroke.toString());
        return send(in);
    };
    // The sentinel deleted (Backspace at the field's start, which the editor turns into joining
    // blocks): a Backspace keystroke, the field's text untouched by the mirror.
    const TextMirror m = h.input.mirror(100);
    h.input.mirrorEdited(m, u"ab", 0, 0, std::nullopt);
    QCOMPARE(keys, std::vector<std::u16string>{u"backspace"});
    QCOMPARE(h.text(), std::u16string(u"ab"));
}

void TestAtramentWeb::appearanceFromMediaQueries()
{
    // The page's matchMedia results as bits: prefers-color-scheme dark, prefers-reduced-motion
    // reduce, prefers-contrast more / forced-colors active.
    QCOMPARE(appearanceFromMask(0), Appearance{});
    QCOMPARE(appearanceFromMask(AppearanceDark), (Appearance{true, false, false, 1}));
    QCOMPARE(appearanceFromMask(AppearanceReducedMotion), (Appearance{false, true, false, 1}));
    QCOMPARE(appearanceFromMask(AppearanceHighContrast), (Appearance{false, false, true, 1}));
    QCOMPARE(appearanceFromMask(AppearanceDark | AppearanceReducedMotion | AppearanceHighContrast),
             (Appearance{true, true, true, 1}));
}

void TestAtramentWeb::damageToPut()
{
    // The whole canvas: no damage given (a first frame, a new size or scale) or the target resized.
    QCOMPARE(putRect(std::nullopt, 1100, 800, false), std::optional(PixelRect{0, 0, 1100, 800}));
    QCOMPARE(putRect(Rect::fromXYWH(10, 10, 5, 5), 1100, 800, true), std::optional(PixelRect{0, 0, 1100, 800}));
    // Nothing changed: nothing to put.
    QCOMPARE(putRect(Rect{}, 1100, 800, false), std::optional<PixelRect>());
    // A damage in device px, rounded out to whole pixels and kept inside the canvas.
    QCOMPARE(putRect(Rect::fromXYWH(10.5f, 20.25f, 30, 10), 1100, 800, false),
             std::optional(PixelRect{10, 20, 31, 11}));
    QCOMPARE(putRect(Rect::fromXYWH(1090, 790, 50, 50), 1100, 800, false), std::optional(PixelRect{1090, 790, 10, 10}));
    QCOMPARE(putRect(Rect::fromXYWH(-5, -5, 10, 10), 1100, 800, false), std::optional(PixelRect{0, 0, 5, 5}));
    // Wholly outside: nothing.
    QCOMPARE(putRect(Rect::fromXYWH(2000, 10, 5, 5), 1100, 800, false), std::optional<PixelRect>());
}

void TestAtramentWeb::touchpadPinchFromCtrlWheel()
{
    // A touchpad's pinch comes as ctrl+wheel with small, fractional pixel deltas; a mouse's
    // ctrl+wheel in whole notches (100 px, or lines) stays a wheel.
    QVERIFY(isTouchpadPinch(ModCtrl, 0, 3.5));
    QVERIFY(isTouchpadPinch(ModCtrl, 0, -12.25));
    QVERIFY(!isTouchpadPinch(ModCtrl, 0, 100));
    QVERIFY(!isTouchpadPinch(ModCtrl, 0, -120));
    QVERIFY(!isTouchpadPinch(ModCtrl, 1, 0.5));
    QVERIFY(!isTouchpadPinch(0, 0, 3.5));
    QCOMPARE(pinchScale(0), 1.0f);
    QVERIFY(pinchScale(-10) > 1.0f); // fingers apart (deltaY < 0): larger
    QVERIFY(pinchScale(10) < 1.0f);
    QVERIFY(qAbs(pinchScale(10) * pinchScale(-10) - 1.0f) < 1e-5f); // symmetric

    Harness h;
    std::vector<PlatformInput> seen;
    h.input.send = [&](const PlatformInput &in) {
        seen.push_back(in);
        return true;
    };
    h.input.pinchWheel({300, 200}, -10, ModCtrl);
    h.input.pinchWheel({300, 200}, -10, ModCtrl);
    h.input.pinchEnd();
    h.input.pinchEnd(); // (again: nothing)
    QCOMPARE(seen.size(), std::size_t(4));
    QCOMPARE(std::get<PinchEvent>(seen[0]).phase, TouchPhase::Started);
    QCOMPARE(std::get<PinchEvent>(seen[0]).scale, 1.0f);
    QCOMPARE(std::get<PinchEvent>(seen[1]).phase, TouchPhase::Moved);
    QCOMPARE(std::get<PinchEvent>(seen[1]).scale, pinchScale(-10));
    QCOMPARE(std::get<PinchEvent>(seen[1]).position, (Point{300, 200}));
    QCOMPARE(std::get<PinchEvent>(seen[2]).phase, TouchPhase::Moved);
    QCOMPARE(std::get<PinchEvent>(seen[3]).phase, TouchPhase::Ended);
    QCOMPARE(std::get<PinchEvent>(seen[3]).scale, 1.0f);
    // A touchpad's pinch is the mouse's (its hover stays under the cursor).
    for (const PlatformInput &in : seen)
        QCOMPARE(std::get<PinchEvent>(in).pointer, PointerKind::Mouse);
}

void TestAtramentWeb::twoFingersPinch()
{
    Harness h;
    std::vector<PlatformInput> seen;
    h.input.send = [&](const PlatformInput &in) {
        seen.push_back(in);
        return true;
    };
    // One finger down, then a second: the first one's touch is cancelled, the pinch starts at
    // their middle; spreading them to twice the distance is a scale of 2 in steps.
    h.input.touch(TouchAction::Start, {100, 100}, 10);
    h.input.fingers({100, 100}, {200, 100}, 20);
    h.input.fingers({75, 100}, {225, 100}, 30);
    h.input.fingers({50, 100}, {250, 100}, 40);
    h.input.fingersUp();
    QCOMPARE(seen.size(), std::size_t(6));
    QVERIFY(std::get<MouseUpEvent>(seen[1]).cancelled);
    QCOMPARE(std::get<PinchEvent>(seen[2]).phase, TouchPhase::Started);
    QCOMPARE(std::get<PinchEvent>(seen[2]).position, (Point{150, 100}));
    QCOMPARE(std::get<PinchEvent>(seen[3]).scale, 1.5f);
    QCOMPARE(std::get<PinchEvent>(seen[4]).scale * std::get<PinchEvent>(seen[3]).scale, 2.0f);
    QCOMPARE(std::get<PinchEvent>(seen[5]).phase, TouchPhase::Ended);
    // Fingers' (no hover after it, as after a tap).
    for (std::size_t i = 2; i < seen.size(); ++i)
        QCOMPARE(std::get<PinchEvent>(seen[i]).pointer, PointerKind::Touch);
    // Lifting the fingers without a pinch going: nothing.
    h.input.fingersUp();
    QCOMPARE(seen.size(), std::size_t(6));
}

void TestAtramentWeb::fileInputFromAPickRequest()
{
    FilePickRequest r;
    r.mimeTypes = {u"image/*", u"application/pdf"};
    const auto one = fileInputOptions(r);
    QVERIFY(one);
    QCOMPARE(one->accept, std::u16string(u"image/*,application/pdf"));
    QVERIFY(!one->multiple);
    QVERIFY(!one->directory);
    r.kind = FilePickRequest::Kind::OpenFiles;
    r.mimeTypes = {};
    const auto many = fileInputOptions(r);
    QVERIFY(many && many->multiple && many->accept.empty());
    r.kind = FilePickRequest::Kind::OpenFolder;
    const auto folder = fileInputOptions(r);
    QVERIFY(folder && folder->directory && folder->multiple);
    // Saving has no file input (the browser saves by downloading): no picker.
    r.kind = FilePickRequest::Kind::SaveFile;
    QVERIFY(!fileInputOptions(r));
}

void TestAtramentWeb::decodedSizeAndPremultiplied()
{
    // The longer side at most maxSide, both scaled alike, never enlarged; 0: as it is.
    QCOMPARE(fitWithin(4000, 3000, 1000), (std::pair{1000, 750}));
    QCOMPARE(fitWithin(3000, 4000, 1000), (std::pair{750, 1000}));
    QCOMPARE(fitWithin(800, 600, 1000), (std::pair{800, 600}));
    QCOMPARE(fitWithin(800, 600, 0), (std::pair{800, 600}));
    QCOMPARE(fitWithin(5000, 1, 100), (std::pair{100, 1})); // a sliver keeps a pixel
    // ImageData's straight RGBA as the hook's premultiplied RGBA.
    std::vector<std::uint8_t> px{255, 128, 0, 255, 200, 100, 50, 128, 10, 20, 30, 0};
    premultiply(px);
    QCOMPARE(px, (std::vector<std::uint8_t>{255, 128, 0, 255, 100, 50, 25, 128, 0, 0, 0, 0}));
}

// A DataTransfer's effectAllowed as the actions a drop may take (the DOM's names).
void TestAtramentWeb::dropEffectsFromTheDom_data()
{
    QTest::addColumn<QString>("effectAllowed");
    QTest::addColumn<int>("actions");
    const int copy = int(DropAction::Copy), move = int(DropAction::Move), link = int(DropAction::Link);
    QTest::newRow("none") << u"none"_s << 0;
    QTest::newRow("copy") << u"copy"_s << copy;
    QTest::newRow("move") << u"move"_s << move;
    QTest::newRow("link") << u"link"_s << link;
    QTest::newRow("copyMove") << u"copyMove"_s << (copy | move);
    QTest::newRow("copyLink") << u"copyLink"_s << (copy | link);
    QTest::newRow("linkMove") << u"linkMove"_s << (link | move);
    QTest::newRow("all") << u"all"_s << (copy | move | link);
    QTest::newRow("uninitialized") << u"uninitialized"_s << (copy | move | link); // (from outside the page)
    QTest::newRow("unknown") << u"wszystko"_s << 0;
}

void TestAtramentWeb::dropEffectsFromTheDom()
{
    QFETCH(QString, effectAllowed);
    QFETCH(int, actions);
    QCOMPARE(int(dropActionsFromDom(effectAllowed.toStdString())), actions);
}

// DataTransfer.types: files ("Files") are an offer's text/uri-list, as the other platforms say.
void TestAtramentWeb::dragTypesAndLines()
{
    QCOMPARE(dragTypesFromDom("text/plain\nFiles\ntext/html"),
             (std::vector<std::string>{"text/plain", "text/uri-list", "text/html"}));
    QCOMPARE(dragTypesFromDom("Files\ntext/uri-list"), (std::vector<std::string>{"text/uri-list"}));
    QVERIFY(dragTypesFromDom("").empty());
    QCOMPARE(linesOf("/dropped/1/żółw.png\n\n/dropped/1/b.txt\n"),
             (std::vector<std::string>{"/dropped/1/żółw.png", "/dropped/1/b.txt"}));
    QVERIFY(linesOf("").empty());
}

namespace {

// WebInput's drag and drop into a recording window: what it was told, what it answers.
struct DragRig {
    WebInput input;
    DropAction answer = DropAction::Copy; // what the element under the pointer would take
    std::vector<std::string> calls;
    std::optional<DragOffer> offer;
    std::optional<DragData> data;
    DropAction chosen = DropAction::None;
    bool takes = true;
    DragRig()
    {
        input.dragEntered = [this](Point p, const DragOffer &o) {
            calls.push_back("enter " + std::to_string(int(p.x)));
            offer = o;
            return answer;
        };
        input.dragMoved = [this](Point p) {
            calls.push_back("move " + std::to_string(int(p.x)));
            return answer;
        };
        input.dragLeft = [this] { calls.push_back("leave"); };
        input.dropped = [this](Point p, const DragData &d, DropAction a) {
            calls.push_back("drop " + std::to_string(int(p.x)));
            data = d;
            chosen = a;
            return takes;
        };
    }
};

} // namespace

// The element's answer is the dropEffect, within what the source allows.
void TestAtramentWeb::dragOverTheWindow()
{
    DragRig r;
    QCOMPARE(int(r.input.dragEnter({10, 5}, "text/plain\nFiles", "copyMove")), int(DropAction::Copy));
    QCOMPARE(r.offer->mimeTypes, (std::vector<std::string>{"text/plain", "text/uri-list"}));
    QCOMPARE(int(r.offer->allowed), int(DropAction::Copy) | int(DropAction::Move));
    r.answer = DropAction::Move;
    QCOMPARE(int(r.input.dragOver({20, 5})), int(DropAction::Move));
    r.answer = DropAction::Link; // not allowed by the source: none
    QCOMPARE(int(r.input.dragOver({30, 5})), int(DropAction::None));
    QCOMPARE(r.calls, (std::vector<std::string>{"enter 10", "move 20", "move 30"}));
    // No window listening: nothing taken.
    WebInput bare;
    QCOMPARE(int(bare.dragEnter({1, 1}, "Files", "all")), int(DropAction::None));
    QCOMPARE(int(bare.dragOver({1, 1})), int(DropAction::None));
    bare.dragLeave();
    QVERIFY(!bare.drop({1, 1}, ""));
}

// The drop: its texts, then its files' paths (written by the page), with the last action answered.
void TestAtramentWeb::dropTextsAndFiles()
{
    DragRig r;
    r.input.dragEnter({10, 5}, "text/plain\nFiles", "all");
    r.input.dragOver({40, 5});
    r.input.dropText("text/plain", u"Zażółć gęślą jaźń");
    r.input.dropText("text/uri-list", u"https://example.com/łąka");
    QVERIFY(r.input.drop({40, 6}, "/dropped/3/łąka.png\n/dropped/3/notatka.md"));
    QCOMPARE(r.calls.back(), std::string("drop 40"));
    QCOMPARE(int(r.chosen), int(DropAction::Copy));
    QCOMPARE(r.data->texts.size(), std::size_t(2));
    QCOMPARE(r.data->texts[0].first, std::string("text/plain"));
    QVERIFY(r.data->texts[0].second == u"Zażółć gęślą jaźń");
    QCOMPARE(r.data->files, (std::vector<std::string>{"/dropped/3/łąka.png", "/dropped/3/notatka.md"}));
    // The next drag starts empty.
    r.input.dragEnter({10, 5}, "Files", "copy");
    QVERIFY(r.input.drop({10, 5}, "/dropped/4/a.txt"));
    QVERIFY(r.data->texts.empty());
    QCOMPARE(r.data->files, (std::vector<std::string>{"/dropped/4/a.txt"}));
}

// A drop where the element took nothing, or after the drag left: not delivered as taken.
void TestAtramentWeb::dropRefusedOrLeft()
{
    DragRig r;
    r.answer = DropAction::None;
    QCOMPARE(int(r.input.dragEnter({10, 5}, "text/plain", "copy")), int(DropAction::None));
    QVERIFY(!r.input.drop({10, 5}, "")); // nothing would take it: not told
    QCOMPARE(r.calls, (std::vector<std::string>{"enter 10"}));
    r.answer = DropAction::Copy;
    r.input.dragEnter({10, 5}, "text/plain", "copy");
    r.input.dropText("text/plain", u"x");
    r.input.dragLeave();
    QCOMPARE(r.calls.back(), std::string("leave"));
    QVERIFY(!r.input.drop({10, 5}, "")); // (left: the drag is over)
    r.input.dragEnter({10, 5}, "text/plain", "copy");
    r.takes = false;
    QVERIFY(!r.input.drop({10, 5}, "")); // the element refused it at the drop
    QVERIFY(r.data->texts.empty());      // (the text of the drag that left is gone)
}

QTEST_GUILESS_MAIN(TestAtramentWeb)
#include "tst_atrament_web.moc"
