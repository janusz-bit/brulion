// The input method's edits of text-input-v3 applied to a real TextInput (src/atrament/freedesktop/
// imeedit.h; docs/ATRAMENT.md "M4: Wayland in full") on the test platform, no compositor: byte
// offsets of UTF-8 against the field's UTF-16, a commit at the caret or over the selection, a
// preedit marked and replaced, the surrounding text deleted around the selection (autocorrect:
// "c" becoming "ć"), the surrounding text sent back without the preedit and within its 4000 bytes,
// the content type of each purpose.
#include "freedesktop/imeedit.h"
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QtTest>

using namespace brulion::atrament;
using namespace brulion::atrament::freedesktop;
using namespace Qt::StringLiterals;

namespace {

QString q(std::u16string_view s)
{
    return QString::fromUtf16(s.data(), qsizetype(s.size()));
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
    explicit Form(Context<Form> &cx, InputHandler::Purpose purpose)
        : field(cx.newEntity<TextInput>(TextInputOptions{u"", true, purpose, {}, {}}))
    { }
    AnyElement render(Window &, Context<Form> &) { return div().sizeFull().p(10).textSize(16).child(field); }
};

// A focused field and its input handler, as the platform's text-input-v3 reaches it.
struct Field {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({400, 300});
    Entity<Form> form;
    explicit Field(std::u16string_view text = {}, InputHandler::Purpose purpose = InputHandler::Purpose::Multiline)
        : form(app.newEntity<Form>(purpose))
    {
        app.openWindow(tw, form);
        tw.settle();
        tw.simulateClick({20, 20});
        if (!text.empty())
            handler().replaceText(std::nullopt, text);
    }
    InputHandler &handler() { return *tw.inputHandler(); }
    std::u16string text() { return form.read(app).field.read(app).text(); }
    InputHandler::Selection selection() { return *handler().selection(); }
    std::optional<Range> marked() { return handler().markedRange(); }
    void caret(int at) { handler().setSelection({at, at}); }
};

ImeEvents commit(const char *text)
{
    ImeEvents e;
    e.commit = text;
    return e;
}

ImeEvents preedit(const char *text, int begin, int end)
{
    ImeEvents e;
    e.preedit = text;
    e.preeditCursorBegin = begin;
    e.preeditCursorEnd = end;
    return e;
}

} // namespace

class TestAtramentImeEdit : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void offsets_data();
    void offsets();
    void commitAtTheCaret();
    void commitOverTheSelection();
    void preeditMarkedThenCommitted();
    void preeditReplacedByTheNext();
    void preeditCaretHidden();
    void autocorrectDeletesBeforeTheCaret();
    void deleteAroundTheSelectionKeepsIt();
    void deleteAtTheEdges();
    void surroundingWithoutThePreedit();
    void surroundingWithinItsBytes();
    void surroundingOfASelection();
    void contentTypes();
    void emptyEvents();
};

void TestAtramentImeEdit::offsets_data()
{
    QTest::addColumn<QString>("text");
    QTest::addColumn<int>("bytes");
    QTest::addColumn<int>("units");
    QTest::newRow("ASCII") << u"abc"_s << 2 << 2;
    QTest::newRow("Polish: two bytes each") << u"zażółć"_s << 6 << 4;
    QTest::newRow("all of it") << u"zażółć"_s << 10 << 6;
    QTest::newRow("a pair: four bytes, two units") << u"a😀b"_s << 5 << 3;
    QTest::newRow("three bytes") << u"€x"_s << 3 << 1;
    QTest::newRow("nothing") << u"zażółć"_s << 0 << 0;
}

void TestAtramentImeEdit::offsets()
{
    QFETCH(QString, text);
    QFETCH(int, bytes);
    QFETCH(int, units);
    const std::string utf8 = text.toStdString();
    const std::u16string utf16 = text.toStdU16String();
    QCOMPARE(unitsInBytes(utf8, bytes), units);
    QCOMPARE(bytesInUnits(utf16, units), bytes);
    // A count ending inside a character takes all of it.
    if (bytes > 1 && units < int(utf16.size()))
        QVERIFY(unitsInBytes(utf8, bytes + 1) >= units);
}

void TestAtramentImeEdit::commitAtTheCaret()
{
    Field f(u"ab");
    f.caret(1);
    applyImeEvents(f.handler(), commit("ż"));
    QCOMPARE(q(f.text()), u"ażb"_s);
    QCOMPARE(f.selection(), (InputHandler::Selection{2, 2}));
    QVERIFY(!f.marked());
}

void TestAtramentImeEdit::commitOverTheSelection()
{
    Field f(u"zażółć");
    f.handler().setSelection({2, 5});
    applyImeEvents(f.handler(), commit("ę"));
    QCOMPARE(q(f.text()), u"zaęć"_s);
    QCOMPARE(f.selection(), (InputHandler::Selection{3, 3}));
}

void TestAtramentImeEdit::preeditMarkedThenCommitted()
{
    Field f(u"za");
    applyImeEvents(f.handler(), preedit("ż", 2, 2));
    QCOMPARE(q(f.text()), u"zaż"_s);
    QCOMPARE(f.marked(), (Range{2, 3}));
    QCOMPARE(f.selection(), (InputHandler::Selection{3, 3}));
    // The next done commits it: the preedit is gone, the text stays once.
    applyImeEvents(f.handler(), commit("ż"));
    QCOMPARE(q(f.text()), u"zaż"_s);
    QVERIFY(!f.marked());
    QCOMPARE(f.selection(), (InputHandler::Selection{3, 3}));
}

void TestAtramentImeEdit::preeditReplacedByTheNext()
{
    Field f(u"x");
    applyImeEvents(f.handler(), preedit("z", 1, 1));
    applyImeEvents(f.handler(), preedit("żó", 2, 2)); // caret inside: after ż
    QCOMPARE(q(f.text()), u"xżó"_s);
    QCOMPARE(f.marked(), (Range{1, 3}));
    QCOMPARE(f.selection(), (InputHandler::Selection{2, 2}));
    // An empty done ends it: the preedit removed, nothing committed.
    applyImeEvents(f.handler(), ImeEvents{});
    QCOMPARE(q(f.text()), u"x"_s);
    QVERIFY(!f.marked());
}

void TestAtramentImeEdit::preeditCaretHidden()
{
    Field f;
    applyImeEvents(f.handler(), preedit("łą", -1, -1));
    QCOMPARE(q(f.text()), u"łą"_s);
    QCOMPARE(f.selection(), (InputHandler::Selection{2, 2})); // (at its end)
}

void TestAtramentImeEdit::autocorrectDeletesBeforeTheCaret()
{
    Field f(u"zażółc");
    ImeEvents e = commit("ć");
    e.deleteBefore = 1; // the "c"
    applyImeEvents(f.handler(), e);
    QCOMPARE(q(f.text()), u"zażółć"_s);
    // Two-byte letters: 4 bytes are two of them.
    ImeEvents twoLetters;
    twoLetters.deleteBefore = 4;
    applyImeEvents(f.handler(), twoLetters);
    QCOMPARE(q(f.text()), u"zażó"_s);
    QCOMPARE(f.selection(), (InputHandler::Selection{4, 4}));
}

void TestAtramentImeEdit::deleteAroundTheSelectionKeepsIt()
{
    Field f(u"abcdef");
    f.handler().setSelection({2, 4}); // "cd"
    ImeEvents e;
    e.deleteBefore = 1;
    e.deleteAfter = 1;
    applyImeEvents(f.handler(), e);
    QCOMPARE(q(f.text()), u"acdf"_s);
    QCOMPARE(f.selection().range(), (Range{1, 3}));
}

void TestAtramentImeEdit::deleteAtTheEdges()
{
    // More than there is: what there is; an emoji (4 bytes, 2 units) whole.
    Field f(u"😀a");
    f.caret(2);
    ImeEvents e;
    e.deleteBefore = 100;
    e.deleteAfter = 100;
    applyImeEvents(f.handler(), e);
    QCOMPARE(q(f.text()), QString());
}

void TestAtramentImeEdit::surroundingWithoutThePreedit()
{
    Field f(u"zażółć gęślą");
    f.caret(6);
    applyImeEvents(f.handler(), preedit("jaźń", 4, 4));
    const std::optional<Surrounding> s = surroundingOf(f.handler());
    QVERIFY(s);
    QCOMPARE(QString::fromStdString(s->text), u"zażółć gęślą"_s);
    QCOMPARE(s->cursor, 10); // after "zażółć": the preedit's place
    QCOMPARE(s->anchor, 10);
}

void TestAtramentImeEdit::surroundingWithinItsBytes()
{
    // 5000 "ą" (10000 bytes), the caret in the middle: 4000 bytes at most, whole letters, the
    // caret where it is in them.
    Field f(std::u16string(5000, u'ą'));
    f.caret(2500);
    const std::optional<Surrounding> s = surroundingOf(f.handler());
    QVERIFY(s);
    QVERIFY2(s->text.size() <= 4000, qPrintable(QString::number(s->text.size())));
    QVERIFY(s->text.size() >= 3998);
    QCOMPARE(s->text.size() % 2, 0u);
    QCOMPARE(s->cursor, 2000);
    QCOMPARE(QString::fromStdString(s->text), QString(int(s->text.size() / 2), u'ą'));
    // A small budget: still whole letters.
    const std::optional<Surrounding> small = surroundingOf(f.handler(), 5);
    QCOMPARE(small->text.size(), 4u);
    QCOMPARE(small->cursor, 2);
}

void TestAtramentImeEdit::surroundingOfASelection()
{
    Field f(u"ala ma kota");
    f.handler().setSelection({7, 4}); // backwards: "ma k"
    const std::optional<Surrounding> s = surroundingOf(f.handler());
    QCOMPARE(QString::fromStdString(s->text), u"ala ma kota"_s);
    QCOMPARE(s->anchor, 7);
    QCOMPARE(s->cursor, 4);
}

void TestAtramentImeEdit::contentTypes()
{
    using P = InputHandler::Purpose;
    QCOMPARE(contentTypeOf(P::Text), (ContentType{0x7, 0}));
    QCOMPARE(contentTypeOf(P::Multiline), (ContentType{0x207, 0}));
    QCOMPARE(contentTypeOf(P::Url), (ContentType{0x1, 5}));
    QCOMPARE(contentTypeOf(P::Email), (ContentType{0x1, 6}));
    QCOMPARE(contentTypeOf(P::Number), (ContentType{0, 3}));
    QCOMPARE(contentTypeOf(P::Password), (ContentType{0xc0, 8}));
    QCOMPARE(contentTypeOf(P::Search), (ContentType{0, 0})); // (no completion, no spell check)
}

// What makes a done empty: none of its parts (an empty preedit or commit string still counts).
void TestAtramentImeEdit::emptyEvents()
{
    QVERIFY(ImeEvents{}.empty());
    QVERIFY(!preedit("", 0, 0).empty());
    QVERIFY(!commit("").empty());
    ImeEvents before;
    before.deleteBefore = 1;
    QVERIFY(!before.empty());
    ImeEvents after;
    after.deleteAfter = 1;
    QVERIFY(!after.empty());
}

QTEST_GUILESS_MAIN(TestAtramentImeEdit)
#include "tst_atrament_imeedit.moc"
