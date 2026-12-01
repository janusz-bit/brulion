// Atrament's Android platform, its pure parts (src/atrament/android, docs/ATRAMENT.md "M4, step
// 2"), on the desktop: Android's InputConnection over a real TextInput on the test platform —
// Gboard's call sequences (composing a word, autocorrect's commit, Backspace taking a word back,
// a suggestion replacing one), the text around the caret, newCursorPosition, deletions that keep
// a composition and never split a surrogate pair, batch edits told once —, a MotionEvent's
// fingers, pens and mice, and a KeyEvent's names and text.
#include "android/androidframe.h"
#include "android/androidinput.h"
#include "android/imeconnection.h"
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QtTest>

#include <array>

using namespace brulion::atrament;
using namespace brulion::atrament::droid;

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/BrulionEmoji.ttf");
        f->setFallbackFamilies({u"Brulion Emoji"});
        return f;
    }();
    return fonts;
}

struct Form {
    Entity<TextInput> field;
    Form(Context<Form> &cx)
        : field(cx.newEntity<TextInput>(TextInputOptions{u"Notatka", true, InputHandler::Purpose::Multiline, {}, {}}))
    { }
    AnyElement render(Window &, Context<Form> &)
    {
        return div().sizeFull().p(10).textSize(16).child(div().w(260).child(field));
    }
};

struct Harness {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({320, 200});
    Entity<Form> form;
    ImeConnection ime{[this] { return tw.inputHandler(); }};
    Harness() : form(app.newEntity<Form>())
    {
        app.openWindow(tw, form);
        tw.settle();
        tw.simulateClick({20, 20}); // focus the field
        tw.settle();
    }
    const TextInput &input() { return form.read(app).field.read(app); }
    QString text() { return QString::fromStdU16String(input().text()); }
    InputHandler::Selection sel() { return input().selection(); }
    std::optional<Range> marked() { return input().markedRange(); }
    void type(std::u16string_view t)
    {
        ime.commitText(t, 1);
        tw.settle();
    }
};

QString q(const std::optional<std::u16string> &s)
{
    return s ? QString::fromStdU16String(*s) : QStringLiteral("<none>");
}

} // namespace

class TestAtramentAndroid : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // A window buffer drawn into straight: only in the renderer's pixel format (RGBA8 / RGBX8), at
    // least the frame's size, rows not overlapping; the view is the frame's size, the buffer's stride.
    void windowBufferAsView_data()
    {
        QTest::addColumn<int>("format");
        QTest::addColumn<int>("bufferWidth");
        QTest::addColumn<int>("bufferHeight");
        QTest::addColumn<int>("stride");
        QTest::addColumn<bool>("direct");
        QTest::newRow("RGBA_8888, its stride wider") << 1 << 1080 << 2400 << 1088 << true;
        QTest::newRow("RGBX_8888") << 2 << 1080 << 2400 << 1080 << true;
        QTest::newRow("RGB_565 (another pixel)") << 4 << 1080 << 2400 << 1088 << false;
        QTest::newRow("RGBA_FP16") << 0x16 << 1080 << 2400 << 1088 << false;
        QTest::newRow("narrower than the frame (a resize under way)") << 1 << 720 << 2400 << 720 << false;
        QTest::newRow("shorter than the frame") << 1 << 1080 << 1200 << 1088 << false;
        QTest::newRow("rows overlapping") << 1 << 1080 << 2400 << 1000 << false;
    }
    void windowBufferAsView()
    {
        QFETCH(int, format);
        QFETCH(int, bufferWidth);
        QFETCH(int, bufferHeight);
        QFETCH(int, stride);
        QFETCH(bool, direct);
        Pixel pixel{};
        const WindowBuffer buffer{&pixel, bufferWidth, bufferHeight, stride, format};
        const std::optional<RasterView> view = directView(buffer, 1080, 2400);
        QCOMPARE(view.has_value(), direct);
        if (view) {
            QCOMPARE(view->data, &pixel);
            QCOMPARE(view->width, 1080);
            QCOMPARE(view->height, 2400);
            QCOMPARE(view->stride, stride);
        }
        // (No memory: never drawn into.)
        QVERIFY(!directView({nullptr, bufferWidth, bufferHeight, stride, format}, 1080, 2400));
    }

    // What the lock answered to draw as the renderer's damage: the whole frame (or more) is no
    // damage; a part is its rectangle.
    void lockedBoundsAsDamage()
    {
        QCOMPARE(damageOf(0, 0, 1080, 2400, 1080, 2400), std::nullopt);
        QCOMPARE(damageOf(-5, -5, 2000, 3000, 1080, 2400), std::nullopt);
        for (const auto &[l, t, r, b] :
             {std::array{1, 0, 1080, 2400}, std::array{0, 1, 1080, 2400}, std::array{0, 0, 1079, 2400},
              std::array{0, 0, 1080, 2399}, std::array{100, 200, 300, 400}}) {
            const std::optional<Rect> d = damageOf(l, t, r, b, 1080, 2400);
            QVERIFY(d);
            QCOMPARE(*d, Rect::fromLTRB(float(l), float(t), float(r), float(b)));
        }
    }

    void gboardComposesAWord()
    {
        Harness h;
        // Letters into a composition; the word and a space committed on the space bar.
        h.ime.setComposingText(u"z", 1);
        h.ime.setComposingText(u"za", 1);
        h.ime.setComposingText(u"zaż", 1);
        QCOMPARE(h.text(), QStringLiteral("zaż"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{0, 3}));
        QCOMPARE(h.ime.state(), std::optional<ImeState>(ImeState{3, 3, 0, 3}));
        h.ime.setComposingText(u"zażółć", 1);
        h.ime.commitText(u"zażółć", 1);
        h.ime.commitText(u" ", 1);
        QCOMPARE(h.text(), QStringLiteral("zażółć "));
        QVERIFY(!h.marked());
        QCOMPARE(h.sel(), (InputHandler::Selection{7, 7}));
        // Autocorrect: the composed "gesla" committed as the word it meant, with its space.
        h.ime.setComposingText(u"gesla", 1);
        h.ime.commitText(u"gęślą ", 1);
        QCOMPARE(h.text(), QStringLiteral("zażółć gęślą "));
        QCOMPARE(h.ime.state(), std::optional<ImeState>(ImeState{13, 13, -1, -1}));
        // Gesture typing: the whole word at once, then finished.
        h.ime.setComposingText(u"jaźń", 1);
        QVERIFY(h.ime.finishComposingText());
        QVERIFY(h.ime.finishComposingText()); // nothing composed: still a valid connection
        QCOMPARE(h.text(), QStringLiteral("zażółć gęślą jaźń"));
        QVERIFY(!h.marked());
        QCOMPARE(h.sel(), (InputHandler::Selection{17, 17}));
    }

    void gboardBackspacesIntoAWord()
    {
        Harness h;
        h.type(u"zażółć ");
        // Backspace: the space, then the word taken back into a composition and shortened.
        h.ime.beginBatchEdit();
        h.ime.deleteSurroundingText(1, 0);
        QVERIFY(h.ime.setComposingRegion(0, 6));
        h.ime.endBatchEdit();
        QCOMPARE(h.text(), QStringLiteral("zażółć"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{0, 6}));
        QCOMPARE(h.sel(), (InputHandler::Selection{6, 6})); // the caret stays where it was
        h.ime.setComposingText(u"zażół", 1);
        QCOMPARE(h.text(), QStringLiteral("zażół"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{0, 5}));
        h.ime.finishComposingText();
        QVERIFY(!h.marked());
        // A region around the caret, the caret kept in it; an empty or reversed one.
        h.ime.setSelection(2, 2);
        h.ime.setComposingRegion(5, 0);
        QCOMPARE(h.marked(), std::optional<Range>(Range{0, 5}));
        QCOMPARE(h.sel(), (InputHandler::Selection{2, 2}));
        QVERIFY(h.ime.setComposingRegion(3, 3));
        QVERIFY(!h.marked());
        QCOMPARE(h.text(), QStringLiteral("zażół"));
    }

    void gboardReplacesAWord()
    {
        Harness h;
        h.type(u"Ala ma kota");
        // A suggestion tapped for "ma": its region marked, the word committed over it.
        h.ime.setComposingRegion(4, 6);
        h.ime.commitText(u"miała", 1);
        QCOMPARE(h.text(), QStringLiteral("Ala miała kota"));
        QCOMPARE(h.sel(), (InputHandler::Selection{9, 9}));
        // A selection replaced by a composition.
        h.ime.setSelection(10, 14);
        h.ime.setComposingText(u"psa", 1);
        QCOMPARE(h.text(), QStringLiteral("Ala miała psa"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{10, 13}));
    }

    void textAroundTheCaret()
    {
        Harness h;
        h.type(u"Zażółć gęślą jaźń");
        h.ime.setSelection(7, 12);
        QCOMPARE(q(h.ime.textBeforeCursor(4)), QStringLiteral("ółć "));
        QCOMPARE(q(h.ime.textBeforeCursor(3)), QStringLiteral("łć "));
        QCOMPARE(q(h.ime.textBeforeCursor(100)), QStringLiteral("Zażółć "));
        QCOMPARE(q(h.ime.textAfterCursor(2)), QStringLiteral(" j"));
        QCOMPARE(q(h.ime.textAfterCursor(100)), QStringLiteral(" jaźń"));
        QCOMPARE(q(h.ime.selectedText()), QStringLiteral("gęślą"));
        QCOMPARE(q(h.ime.textBeforeCursor(0)), QString());
        const std::optional<ExtractedText> all = h.ime.extractedText(0);
        QVERIFY(all);
        QCOMPARE(QString::fromStdU16String(all->text), QStringLiteral("Zażółć gęślą jaźń"));
        QCOMPARE(all->startOffset, 0);
        QCOMPARE(all->selectionStart, 7);
        QCOMPARE(all->selectionEnd, 12);
        QCOMPARE(QString::fromStdU16String(h.ime.extractedText(6)->text), QStringLiteral("Zażółć"));
        QCOMPARE(QString::fromStdU16String(h.ime.extractedText(1)->text), QStringLiteral("Z"));
        // A selection made backwards is still start ≤ end for the input method.
        h.ime.setSelection(12, 7);
        QCOMPARE(h.ime.state(), std::optional<ImeState>(ImeState{7, 12, -1, -1}));
        QCOMPARE(h.sel(), (InputHandler::Selection{12, 7}));
        h.ime.selectAll();
        QCOMPARE(q(h.ime.selectedText()), QStringLiteral("Zażółć gęślą jaźń"));
    }

    void newCursorPosition()
    {
        Harness h;
        h.type(u"ab");
        // ≤ 0: before the new text (0 at its start, -1 one before); > 0: after it (1 at its end).
        h.ime.commitText(u"XY", 0);
        QCOMPARE(h.text(), QStringLiteral("abXY"));
        QCOMPARE(h.sel(), (InputHandler::Selection{2, 2}));
        h.ime.commitText(u"-", -1);
        QCOMPARE(h.text(), QStringLiteral("ab-XY"));
        QCOMPARE(h.sel(), (InputHandler::Selection{1, 1}));
        h.ime.setSelection(5, 5);
        h.ime.commitText(u"!", 100); // past the end: at the end
        QCOMPARE(h.sel(), (InputHandler::Selection{6, 6}));
        h.ime.setSelection(0, 0);
        h.ime.setComposingText(u"zż", 2);
        QCOMPARE(h.text(), QStringLiteral("zżab-XY!"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{0, 2}));
        QCOMPARE(h.sel(), (InputHandler::Selection{3, 3}));
    }

    void deletionsAroundTheCaret()
    {
        Harness h;
        h.type(u"ala ma kota");
        h.ime.setSelection(6, 6);
        QVERIFY(h.ime.deleteSurroundingText(2, 1));
        QCOMPARE(h.text(), QStringLiteral("ala kota"));
        QCOMPARE(h.sel(), (InputHandler::Selection{4, 4}));
        // Past the ends: only what is there.
        h.ime.deleteSurroundingText(100, 0);
        QCOMPARE(h.text(), QStringLiteral("kota"));
        // Around a selection: before its start and after its end, the selection kept.
        h.ime.setSelection(1, 3);
        h.ime.deleteSurroundingText(1, 1);
        QCOMPARE(h.text(), QStringLiteral("ot"));
        QCOMPARE(h.sel(), (InputHandler::Selection{0, 2}));
    }

    void deletionKeepsTheComposition()
    {
        Harness h;
        h.type(u"ala ma");
        h.ime.setComposingRegion(0, 3);
        h.ime.deleteSurroundingText(1, 0);
        QCOMPARE(h.text(), QStringLiteral("ala m"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{0, 3}));
        QCOMPARE(h.sel(), (InputHandler::Selection{5, 5}));
        // A deletion before the composition moves it.
        h.ime.setComposingRegion(4, 5);
        h.ime.setSelection(4, 4);
        h.ime.deleteSurroundingText(2, 0);
        QCOMPARE(h.text(), QStringLiteral("alm"));
        QCOMPARE(h.marked(), std::optional<Range>(Range{2, 3}));
    }

    void surrogatePairs()
    {
        Harness h;
        h.type(u"a😀b");
        h.ime.setSelection(3, 3);                                     // after the emoji (two code units)
        QCOMPARE(q(h.ime.textBeforeCursor(1)), QStringLiteral("😀")); // never half of it
        h.ime.deleteSurroundingTextInCodePoints(1, 0);
        QCOMPARE(h.text(), QStringLiteral("ab"));
        h.type(u"😀");
        QCOMPARE(h.text(), QStringLiteral("a😀b"));
        QCOMPARE(h.sel(), (InputHandler::Selection{3, 3}));
        // In code units: one unit of a pair takes the whole pair.
        h.ime.deleteSurroundingText(1, 0);
        QCOMPARE(h.text(), QStringLiteral("ab"));
        h.ime.setSelection(1, 1);
        h.type(u"😀");
        h.ime.setSelection(1, 1);
        h.ime.deleteSurroundingText(0, 1);
        QCOMPARE(h.text(), QStringLiteral("ab"));
        // In code points after the caret too.
        h.ime.setSelection(1, 1);
        h.type(u"😀");
        h.ime.setSelection(1, 1);
        QVERIFY(h.ime.deleteSurroundingTextInCodePoints(0, 1));
        QCOMPARE(h.text(), QStringLiteral("ab"));
        QCOMPARE(codeUnitsBefore(u"a😀b", 3, 2), 3);
        QCOMPARE(codeUnitsBefore(u"ab", 0, 0), 0);
        QCOMPARE(codeUnitsBefore(u"ab", 2, 0), 0);
        // The surrogates' ends: U+10400 (D801 DC00) and U+10FFFF (DBFF DFFF) are pairs; U+E000 is not.
        QCOMPARE(codeUnitsBefore(u"a\U00010400", 3, 1), 2);
        QCOMPARE(codeUnitsBefore(u"a\U0010FFFF", 3, 1), 2);
        QCOMPARE(codeUnitsBefore(u"\uD7FF\uE000", 2, 1), 1);
        QCOMPARE(codeUnitsAfter(u"\U00010400a", 0, 1), 2);
        QCOMPARE(codeUnitsAfter(u"\U0010FFFFa", 0, 1), 2);
        QCOMPARE(codeUnitsAfter(u"\uE000\uD7FF", 0, 1), 1);
        // Lone surrogates are units of their own: two low ones, a high one before U+E000.
        QCOMPARE(codeUnitsBefore(std::u16string{char16_t(0xDC00), char16_t(0xDC00)}, 2, 1), 1);
        QCOMPARE(codeUnitsBefore(std::u16string{char16_t(0xD800), char16_t(0xE000)}, 2, 1), 1);
        // The first code point of the text, in code points.
        h.ime.setSelection(1, 1);
        QVERIFY(h.ime.deleteSurroundingTextInCodePoints(1, 0));
        QCOMPARE(h.text(), QStringLiteral("b"));
        QCOMPARE(codeUnitsAfter(u"a😀b", 1, 1), 2);
        QCOMPARE(codeUnitsAfter(u"a😀b", 1, 9), 3);
        QCOMPARE(codeUnitsBefore(u"a😀b", 0, 1), 0);
    }

    void compositionIsOneUndoStep()
    {
        Harness h;
        h.type(u"ala ");
        h.ime.setComposingText(u"k", 1);
        h.ime.setComposingText(u"ko", 1);
        h.ime.setComposingText(u"kot", 1);
        h.ime.commitText(u"kot", 1);
        QCOMPARE(h.text(), QStringLiteral("ala kot"));
        h.tw.simulateKeystrokes(u"ctrl-z");
        h.tw.settle();
        QCOMPARE(h.text(), QStringLiteral("ala "));
    }

    void stateToldOncePerBatch()
    {
        Harness h;
        QCOMPARE(h.ime.stateToReport(), std::optional<ImeState>(ImeState{0, 0, -1, -1}));
        QVERIFY(!h.ime.stateToReport()); // the same: nothing new
        h.ime.beginBatchEdit();
        h.ime.setComposingText(u"k", 1);
        h.ime.setComposingText(u"ko", 1);
        QVERIFY(!h.ime.stateToReport()); // inside a batch
        h.ime.endBatchEdit();
        QCOMPARE(h.ime.stateToReport(), std::optional<ImeState>(ImeState{2, 2, 0, 2}));
        h.ime.endBatchEdit(); // one too many: harmless
        QVERIFY(!h.ime.inBatch());
        h.ime.forget(); // after a restartInput
        QCOMPARE(h.ime.stateToReport(), std::optional<ImeState>(ImeState{2, 2, 0, 2}));
    }

    void noFieldNoConnection()
    {
        ImeConnection ime([] { return static_cast<InputHandler *>(nullptr); });
        QVERIFY(!ime.commitText(u"a", 1));
        QVERIFY(!ime.setComposingText(u"a", 1));
        QVERIFY(!ime.setComposingRegion(0, 1));
        QVERIFY(!ime.finishComposingText());
        QVERIFY(!ime.deleteSurroundingText(1, 1));
        QVERIFY(!ime.deleteSurroundingTextInCodePoints(1, 1));
        QVERIFY(!ime.setSelection(0, 0));
        QVERIFY(!ime.selectAll());
        QVERIFY(!ime.textBeforeCursor(1));
        QVERIFY(!ime.textAfterCursor(1));
        QVERIFY(!ime.selectedText());
        QVERIFY(!ime.extractedText(0));
        QVERIFY(!ime.state());
        QVERIFY(!ime.stateToReport());
    }

    void fingerTaps()
    {
        MotionRouter r;
        std::vector<PlatformInput> in =
                r.route({motion::Down, motion::ToolFinger, 0, 0, {10, 20}, {}, EventTime(1000)});
        QCOMPARE(in.size(), std::size_t(1));
        const auto *down = std::get_if<MouseDownEvent>(&in[0]);
        QVERIFY(down);
        QCOMPARE(down->pointer, PointerKind::Touch);
        QCOMPARE(down->position, (Point{10, 20}));
        QCOMPARE(down->clickCount, 1);
        QCOMPARE(down->time, EventTime(1000));
        in = r.route({motion::Move, motion::ToolFinger, 0, 0, {12, 22}, {}, EventTime(1010)});
        const auto *move = std::get_if<MouseMoveEvent>(&in.at(0));
        QVERIFY(move);
        QCOMPARE(move->pressedButton, std::optional<MouseButton>(MouseButton::Left));
        QCOMPARE(move->pointer, PointerKind::Touch);
        in = r.route({motion::Up, motion::ToolFinger, 0, 0, {12, 22}, {}, EventTime(1050)});
        const auto *up = std::get_if<MouseUpEvent>(&in.at(0));
        QVERIFY(up);
        QVERIFY(!up->cancelled);
        // A second tap soon and near: a double click; a third: a triple; far away: one again.
        r.route({motion::Down, motion::ToolFinger, 0, 0, {14, 20}, {}, EventTime(1200)});
        in = r.route({motion::Up, motion::ToolFinger, 0, 0, {14, 20}, {}, EventTime(1250)});
        QCOMPARE(std::get<MouseUpEvent>(in.at(0)).clickCount, 2);
        in = r.route({motion::Down, motion::ToolFinger, 0, 0, {14, 21}, {}, EventTime(1400)});
        QCOMPARE(std::get<MouseDownEvent>(in.at(0)).clickCount, 3);
        r.route({motion::Up, motion::ToolFinger, 0, 0, {14, 21}, {}, EventTime(1450)});
        in = r.route({motion::Down, motion::ToolFinger, 0, 0, {200, 21}, {}, EventTime(1500)});
        QCOMPARE(std::get<MouseDownEvent>(in.at(0)).clickCount, 1);
        r.route({motion::Up, motion::ToolFinger, 0, 0, {200, 21}, {}, EventTime(1550)});
        in = r.route({motion::Down, motion::ToolFinger, 0, 0, {200, 21}, {}, EventTime(2500)}); // too late
        QCOMPARE(std::get<MouseDownEvent>(in.at(0)).clickCount, 1);
        r.route({motion::Up, motion::ToolFinger, 0, 0, {200, 21}, {}, EventTime(2550)});
        // Near the last tap far from the origin: a double tap (the distance between them counts).
        in = r.route({motion::Down, motion::ToolFinger, 0, 0, {210, 30}, {}, EventTime(2700)});
        QCOMPARE(std::get<MouseDownEvent>(in.at(0)).clickCount, 2);
        r.route({motion::Up, motion::ToolFinger, 0, 0, {210, 30}, {}, EventTime(2750)});
        // After a cancelled press, the next tap counts from one.
        r.route({motion::Down, motion::ToolFinger, 0, 0, {210, 30}, {}, EventTime(2800)});
        r.route({motion::Cancel, motion::ToolFinger, 0, 0, {210, 30}, {}, EventTime(2810)});
        in = r.route({motion::Down, motion::ToolFinger, 0, 0, {210, 30}, {}, EventTime(2850)});
        QCOMPARE(std::get<MouseDownEvent>(in.at(0)).clickCount, 1);
    }

    void aSecondFingerCancels()
    {
        MotionRouter r;
        r.route({motion::Down, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(0)});
        std::vector<PlatformInput> in =
                r.route({motion::PointerDown, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(5), 2});
        // The press cancelled, a pinch started (twoFingersPinch follows it).
        QCOMPARE(in.size(), std::size_t(2));
        QVERIFY(std::get<MouseUpEvent>(in[0]).cancelled);
        QVERIFY(std::holds_alternative<PinchEvent>(in[1]));
        // No press for the fingers' moves, and none for the last one after the pinch.
        for (const PlatformInput &e : r.route({motion::Move, motion::ToolFinger, 0, 0, {30, 30}, {}, EventTime(10), 2}))
            QVERIFY(std::holds_alternative<PinchEvent>(e));
        r.route({motion::PointerUp, motion::ToolFinger, 0, 0, {30, 30}, {}, EventTime(15), 2});
        QVERIFY(r.route({motion::Move, motion::ToolFinger, 0, 0, {35, 30}, {}, EventTime(18)}).empty());
        QVERIFY(r.route({motion::Up, motion::ToolFinger, 0, 0, {30, 30}, {}, EventTime(20)}).empty());
        // The system takes the touch: cancelled too.
        r.route({motion::Down, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(100)});
        in = r.route({motion::Cancel, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(110)});
        QVERIFY(std::get<MouseUpEvent>(in.at(0)).cancelled);
        QVERIFY(r.route({motion::Up, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(120)}).empty());
    }

    // Two fingers: the first's press cancelled, a pinch around their center — its scale each step
    // relative to the step before, 1 at its start and end —, the rest of the gesture nobody's.
    void twoFingersPinch()
    {
        MotionRouter r;
        r.route({motion::Down, motion::ToolFinger, 0, 0, {100, 100}, {}, EventTime(0)});
        std::vector<PlatformInput> in =
                r.route({motion::PointerDown, motion::ToolFinger, 0, 0, {100, 100}, {}, EventTime(10), 2, {200, 100}});
        QCOMPARE(in.size(), std::size_t(2));
        QVERIFY(std::get<MouseUpEvent>(in[0]).cancelled);
        const auto &start = std::get<PinchEvent>(in[1]);
        QCOMPARE(start.phase, TouchPhase::Started);
        QCOMPARE(start.scale, 1.0f);
        QCOMPARE(start.position, (Point{150, 100}));
        QCOMPARE(start.pointer, PointerKind::Touch);
        // Apart to twice the distance: × 2; then back to 150: × 0.75.
        in = r.route({motion::Move, motion::ToolFinger, 0, 0, {50, 100}, {}, EventTime(20), 2, {250, 100}});
        const auto &wider = std::get<PinchEvent>(in.at(0));
        QCOMPARE(wider.phase, TouchPhase::Moved);
        QCOMPARE(wider.scale, 2.0f);
        QCOMPARE(wider.position, (Point{150, 100}));
        in = r.route({motion::Move, motion::ToolFinger, 0, 0, {75, 100}, {}, EventTime(30), 2, {225, 100}});
        QCOMPARE(std::get<PinchEvent>(in.at(0)).scale, 0.75f);
        // A finger up: the pinch ends; the last finger's moves and its release are nobody's.
        in = r.route({motion::PointerUp, motion::ToolFinger, 0, 0, {75, 100}, {}, EventTime(40), 2, {225, 100}});
        const auto &end = std::get<PinchEvent>(in.at(0));
        QCOMPARE(end.phase, TouchPhase::Ended);
        QCOMPARE(end.scale, 1.0f);
        QVERIFY(r.route({motion::Move, motion::ToolFinger, 0, 0, {80, 100}, {}, EventTime(50)}).empty());
        QVERIFY(r.route({motion::Up, motion::ToolFinger, 0, 0, {80, 100}, {}, EventTime(60)}).empty());
        // The system takes a pinch: it ends.
        r.route({motion::Down, motion::ToolFinger, 0, 0, {100, 100}, {}, EventTime(100)});
        r.route({motion::PointerDown, motion::ToolFinger, 0, 0, {100, 100}, {}, EventTime(110), 2, {120, 100}});
        in = r.route({motion::Cancel, motion::ToolFinger, 0, 0, {100, 100}, {}, EventTime(120), 2, {120, 100}});
        QCOMPARE(std::get<PinchEvent>(in.at(0)).phase, TouchPhase::Ended);
        // Fingers on one point (no distance): no scale from it.
        r.route({motion::Down, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(200)});
        r.route({motion::PointerDown, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(210), 2, {10, 10}});
        in = r.route({motion::Move, motion::ToolFinger, 0, 0, {10, 10}, {}, EventTime(220), 2, {20, 10}});
        QCOMPARE(std::get<PinchEvent>(in.at(0)).scale, 1.0f);
    }

    void pensAndMice()
    {
        MotionRouter r;
        std::vector<PlatformInput> in = r.route({motion::Down, motion::ToolStylus, 0, 0, {1, 2}, {}, EventTime(0)});
        QCOMPARE(std::get<MouseDownEvent>(in.at(0)).pointer, PointerKind::Pen);
        r.route({motion::Up, motion::ToolStylus, 0, 0, {1, 2}, {}, EventTime(10)});
        // A mouse: its button from the button state, Ctrl from the meta state, hovering, leaving.
        in = r.route(
                {motion::Down, motion::ToolMouse, motion::ButtonSecondary, meta::Ctrl, {5, 5}, {}, EventTime(100)});
        const auto &down = std::get<MouseDownEvent>(in.at(0));
        QCOMPARE(down.pointer, PointerKind::Mouse);
        QCOMPARE(down.button, MouseButton::Right);
        QVERIFY(down.modifiers.control);
        in = r.route({motion::Up, motion::ToolMouse, 0, 0, {5, 5}, {}, EventTime(150)});
        QCOMPARE(std::get<MouseUpEvent>(in.at(0)).button, MouseButton::Right);
        in = r.route({motion::HoverMove, motion::ToolMouse, 0, 0, {7, 8}, {}, EventTime(200)});
        const auto &hover = std::get<MouseMoveEvent>(in.at(0));
        QVERIFY(!hover.pressedButton);
        QCOMPARE(hover.position, (Point{7, 8}));
        in = r.route({motion::HoverExit, motion::ToolMouse, 0, 0, {7, 8}, {}, EventTime(210)});
        QVERIFY(std::holds_alternative<MouseExitEvent>(in.at(0)));
        // The wheel: up (AXIS_VSCROLL > 0) moves towards the start, right (AXIS_HSCROLL > 0) on.
        in = r.route({motion::Scroll, motion::ToolMouse, 0, 0, {7, 8}, {0.5f, 1}, EventTime(220)});
        const auto &wheel = std::get<ScrollWheelEvent>(in.at(0));
        QCOMPARE(wheel.delta, (Point{0.5f * kWheelLine, -kWheelLine}));
        QVERIFY(!wheel.precise);
        // A second Down while pressed (a mouse's other button) changes nothing.
        r.route({motion::Down, motion::ToolMouse, motion::ButtonPrimary, 0, {5, 5}, {}, EventTime(300)});
        QVERIFY(r.route({motion::Down, motion::ToolMouse, motion::ButtonPrimary, 0, {5, 5}, {}, EventTime(301)})
                        .empty());
        QCOMPARE(
                std::get<MouseUpEvent>(r.route({motion::Up, motion::ToolMouse, 0, 0, {5, 5}, {}, EventTime(302)}).at(0))
                        .button,
                MouseButton::Left);
        // A move with nothing pressed and no hover: nothing.
        QVERIFY(r.route({motion::Move, motion::ToolFinger, 0, 0, {5, 5}, {}, EventTime(400)}).empty());
        QVERIFY(r.route({motion::Up, motion::ToolFinger, 0, 0, {5, 5}, {}, EventTime(410)}).empty());
        QVERIFY(r.route({42, motion::ToolFinger, 0, 0, {5, 5}, {}, EventTime(420)}).empty()); // unknown
    }

    void keys_data()
    {
        QTest::addColumn<int>("keyCode");
        QTest::addColumn<int>("metaState");
        QTest::addColumn<uint>("base");
        QTest::addColumn<uint>("typed");
        QTest::addColumn<QString>("keystroke");
        QTest::addColumn<QString>("text");
        QTest::newRow("a letter") << 29 << 0 << uint('a') << uint('a') << "a" << "a";
        QTest::newRow("shift") << 29 << meta::Shift << uint('a') << uint('A') << "shift-a" << "A";
        QTest::newRow("alt types ą") << 29 << meta::Alt << uint('a') << uint(0x105) << "alt-a" << QStringLiteral("ą");
        QTest::newRow("ctrl types nothing") << 29 << meta::Ctrl << uint('a') << uint(0) << "ctrl-a" << "";
        QTest::newRow("ctrl with a char") << 31 << meta::Ctrl << uint('c') << uint('c') << "ctrl-c" << "";
        QTest::newRow("meta") << 29 << meta::Meta << uint('a') << uint('a') << "super-a" << "";
        QTest::newRow("a digit") << 8 << 0 << uint('1') << uint('1') << "1" << "1";
        QTest::newRow("enter") << 66 << 0 << uint('\n') << uint('\n') << "enter" << "";
        QTest::newRow("numpad enter") << 160 << 0 << uint('\n') << uint('\n') << "enter" << "";
        QTest::newRow("backspace") << 67 << 0 << uint(0) << uint(0) << "backspace" << "";
        QTest::newRow("forward delete") << 112 << 0 << uint(0) << uint(0) << "delete" << "";
        QTest::newRow("tab") << 61 << 0 << uint('\t') << uint('\t') << "tab" << "";
        QTest::newRow("shift tab") << 61 << meta::Shift << uint('\t') << uint('\t') << "shift-tab" << "";
        QTest::newRow("escape") << 111 << 0 << uint(0) << uint(0) << "escape" << "";
        QTest::newRow("left") << 21 << 0 << uint(0) << uint(0) << "left" << "";
        QTest::newRow("right") << 22 << meta::Shift << uint(0) << uint(0) << "shift-right" << "";
        QTest::newRow("up") << 19 << 0 << uint(0) << uint(0) << "up" << "";
        QTest::newRow("down") << 20 << 0 << uint(0) << uint(0) << "down" << "";
        QTest::newRow("home") << 122 << 0 << uint(0) << uint(0) << "home" << "";
        QTest::newRow("end") << 123 << 0 << uint(0) << uint(0) << "end" << "";
        QTest::newRow("page up") << 92 << 0 << uint(0) << uint(0) << "pageup" << "";
        QTest::newRow("page down") << 93 << 0 << uint(0) << uint(0) << "pagedown" << "";
        QTest::newRow("insert") << 124 << 0 << uint(0) << uint(0) << "insert" << "";
        QTest::newRow("space") << 62 << 0 << uint(' ') << uint(' ') << "space" << " ";
        QTest::newRow("ctrl space") << 62 << meta::Ctrl << uint(' ') << uint(' ') << "ctrl-space" << "";
        QTest::newRow("f5") << 135 << 0 << uint(0) << uint(0) << "f5" << "";
        QTest::newRow("f12") << 142 << 0 << uint(0) << uint(0) << "f12" << "";
        QTest::newRow("back") << 4 << 0 << uint(0) << uint(0) << "back" << "";
        QTest::newRow("menu") << 82 << 0 << uint(0) << uint(0) << "menu" << "";
        QTest::newRow("minus") << 69 << 0 << uint('-') << uint('-') << "-" << "-";
        QTest::newRow("an emoji key") << 0 << 0 << uint(0x1F600) << uint(0x1F600)
                                      << QStringLiteral("😀") << QStringLiteral("😀");
        QTest::newRow("nothing") << 0 << 0 << uint(0) << uint(0) << "" << "";
        QTest::newRow("before A, no char") << 28 << 0 << uint(0) << uint(0) << "" << "";
        QTest::newRow("z") << 54 << 0 << uint(0) << uint('z') << "z" << "z";
        QTest::newRow("after Z: comma") << 55 << 0 << uint(',') << uint(',') << "," << ",";
        QTest::newRow("before F1") << 130 << 0 << uint(0) << uint(0) << "" << "";
        QTest::newRow("f1") << 131 << 0 << uint(0) << uint(0) << "f1" << "";
        QTest::newRow("after F12") << 143 << 0 << uint(0) << uint(0) << "" << "";
        QTest::newRow("an upper-case char named") << 0 << meta::Shift << uint('Q') << uint('Q') << "shift-q" << "Q";
        QTest::newRow("A named a") << 0 << meta::Shift << uint('A') << uint('A') << "shift-a" << "A";
        QTest::newRow("@ before A") << 0 << 0 << uint('@') << uint('@') << "@" << "@";
        QTest::newRow("[ after Z") << 0 << 0 << uint('[') << uint('[') << "[" << "[";
        QTest::newRow("U+10000") << 0 << 0 << uint(0x10000) << uint(0x10000) << QString::fromUcs4(U"\U00010000")
                                 << QString::fromUcs4(U"\U00010000");
        QTest::newRow("U+FFFD") << 0 << 0 << uint(0xFFFD) << uint(0xFFFD)
                                << QStringLiteral("\uFFFD") << QStringLiteral("\uFFFD");
        QTest::newRow("a C1 control") << 0 << 0 << uint(0x9F) << uint(0x9F) << "" << "";
        QTest::newRow("no-break space") << 0 << 0 << uint(0xA0) << uint(0xA0)
                                        << QStringLiteral("\u00A0") << QStringLiteral("\u00A0");
        QTest::newRow("a control") << 0 << 0 << uint(0x1F) << uint(0x1F) << "" << "";
        QTest::newRow("delete char") << 0 << 0 << uint(0x7F) << uint(0x7F) << "" << "";
        QTest::newRow("the last code point") << 0 << 0 << uint(0x10FFFF) << uint(0x10FFFF)
                                             << QString::fromUcs4(U"\U0010FFFF") << QString::fromUcs4(U"\U0010FFFF");
        QTest::newRow("past Unicode") << 0 << 0 << uint(0x110000) << uint(0x110000) << "" << "";
    }
    void keys()
    {
        QFETCH(int, keyCode);
        QFETCH(int, metaState);
        QFETCH(uint, base);
        QFETCH(uint, typed);
        QFETCH(QString, keystroke);
        QFETCH(QString, text);
        const Keystroke k = keystrokeFromKeyCode(keyCode, metaState, char32_t(base), char32_t(typed));
        QCOMPARE(QString::fromStdU16String(k.toString()), keystroke);
        QCOMPARE(QString::fromStdU16String(k.keyChar), text);
    }

    void modifiers()
    {
        const Modifiers m = modifiersFromMeta(meta::Shift | meta::Alt | meta::Ctrl | meta::Meta | meta::Function);
        QVERIFY(m.shift && m.alt && m.control && m.platform && m.function);
        QVERIFY(!modifiersFromMeta(0).any());
    }
};

QTEST_GUILESS_MAIN(TestAtramentAndroid)
#include "tst_atrament_android.moc"
