// The Search view's field drawn by Atrament (docs/ATRAMENT.md "The views in Atrament (M3)", Search,
// the field; views/atrament/searchfield.h): one TextInput kept focused, its inputs from the look's
// map, its outputs actions — what is typed, the keys that move and open the results, Escape.
#include "pageicons.h"
#include "searchfield.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<SearchFieldView> view;
    QStringList actions; // "action key=value …"

    Harness() : tw(platform->newWindow({600, 60}, 1))
    {
        view = app.newEntity<SearchFieldView>(nullptr);
        view.update(app, [this](SearchFieldView &v, at::Context<SearchFieldView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            v.setLook(SearchFieldLook::fromMap({{u"placeholder"_s, u"Szukaj we wszystkich notatkach…"_s},
                                                {u"label"_s, u"Wyszukiwanie"_s}}),
                      cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    at::Window &window() { return *app.windows().front(); }
    QString fieldText() { return str(view.read(app).input().read(app).text()); }
    void setLook(const QVariantMap &map)
    {
        view.update(app, [&map](SearchFieldView &v, at::Context<SearchFieldView> &cx) {
            v.setLook(SearchFieldLook::fromMap(map), cx);
        });
        tw.settle();
    }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
};

} // namespace

class TestAtramentSearchField : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void typedTextTold();
    void composedWordToldOnceCommitted();
    void lookTextSetNotEchoed();
    void keysAskTheView_data();
    void keysAskTheView();
    void keysAreNotTheFieldsToo();
    void escapeClearsThenAsks();
    void clearButton();
};

// The field has the keyboard from the start (its window's focus); what is typed is told each
// time ("text"), named for screen readers by the look's label.
void TestAtramentSearchField::typedTextTold()
{
    Harness h;
    QVERIFY(h.view.read(h.app).input().read(h.app).focusHandle().isFocused(h.window()));
    const at::AccessibilityNode *field = h.node(at::Role::TextInput, u"");
    QVERIFY(field);
    QCOMPARE(str(field->name), u"Wyszukiwanie"_s);
    QCOMPARE(str(field->description), u"Szukaj we wszystkich notatkach…"_s);
    // (A new look: its words in the next frame.)
    h.setLook({{u"placeholder"_s, u"Szukaj w Projekty…"_s}, {u"label"_s, u"Szukaj"_s}});
    field = h.node(at::Role::TextInput, u"");
    QCOMPARE(str(field->name), u"Szukaj"_s);
    QCOMPARE(str(field->description), u"Szukaj w Projekty…"_s);
    h.tw.simulateTyping(u"żółw");
    QCOMPARE(h.fieldText(), u"żółw"_s);
    QCOMPARE(h.actions.last(), u"text text=żółw"_s);
    QCOMPARE(h.actions.size(), 4);
}

// A word an input method composes is told once it is committed, not while it is marked.
void TestAtramentSearchField::composedWordToldOnceCommitted()
{
    Harness h;
    h.tw.simulateComposition(u"kot");
    QVERIFY(h.actions.isEmpty());
    // (While it is composed the host's query does not replace it, and the keys are the input
    // method's.)
    QCOMPARE(h.fieldText(), u"kot"_s);
    h.setLook({{u"query"_s, u"pies"_s}});
    QCOMPARE(h.fieldText(), u"kot"_s);
    QVERIFY(h.view.read(h.app).input().read(h.app).markedRange());
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateCommit(u"kot");
    QCOMPARE(h.actions, (QStringList{u"text text=kot"_s}));
    // (↓ while a word is composed is the input method's and the field's, not a move.)
    h.tw.simulateComposition(u"ek");
    h.tw.simulateKeystrokes(u"down");
    QVERIFY2(!h.actions.join(u'|').contains(u"move"_s), qPrintable(h.actions.join(u'|')));
}

// The look's `query` (a recent search picked, a route's query) is put into the field and not told
// back; the same text again changes nothing.
void TestAtramentSearchField::lookTextSetNotEchoed()
{
    Harness h;
    h.setLook({{u"query"_s, u"remont"_s}});
    QCOMPARE(h.fieldText(), u"remont"_s);
    QVERIFY(h.actions.isEmpty());
    h.tw.simulateTyping(u"y");
    QCOMPARE(h.actions, (QStringList{u"text text=remonty"_s}));
    h.setLook({{u"query"_s, u"remonty"_s}}); // (the host's echo of what was typed)
    QCOMPARE(h.fieldText(), u"remonty"_s);
    QCOMPARE(h.actions.size(), 1);
}

void TestAtramentSearchField::keysAskTheView_data()
{
    QTest::addColumn<QString>("keys");
    QTest::addColumn<QString>("action");
    QTest::newRow("down") << u"down"_s << u"move by=1"_s;
    QTest::newRow("up") << u"up"_s << u"move by=-1"_s;
    QTest::newRow("page down") << u"pagedown"_s << u"move by=8"_s;
    QTest::newRow("page up") << u"pageup"_s << u"move by=-8"_s;
    QTest::newRow("enter") << u"enter"_s << u"accept newTab=false"_s;
    QTest::newRow("ctrl-enter") << u"ctrl-enter"_s << u"accept newTab=true"_s;
}

// ↓ ↑ PageDown PageUp move the current result, Enter opens it (Ctrl+Enter in a new tab).
void TestAtramentSearchField::keysAskTheView()
{
    QFETCH(QString, keys);
    QFETCH(QString, action);
    Harness h;
    h.tw.simulateKeystrokes(keys.toStdU16String());
    QCOMPARE(h.actions, (QStringList{action}));
}

// The keys the view asks for are not the field's as well: ↑ does not take the caret to the start,
// ↓ not to the end.
void TestAtramentSearchField::keysAreNotTheFieldsToo()
{
    Harness h;
    h.tw.simulateTyping(u"ab");
    h.tw.simulateKeystrokes(u"left up");
    h.tw.simulateTyping(u"c");
    QCOMPARE(h.fieldText(), u"acb"_s);
    h.tw.simulateKeystrokes(u"down");
    h.tw.simulateTyping(u"d");
    QCOMPARE(h.fieldText(), u"acdb"_s);
}

// Escape clears the text (told); in an empty field it is the view's own Escape.
void TestAtramentSearchField::escapeClearsThenAsks()
{
    Harness h;
    h.tw.simulateTyping(u"ab");
    h.actions.clear();
    h.tw.simulateKeystrokes(u"escape");
    QCOMPARE(h.fieldText(), QString());
    QCOMPARE(h.actions, (QStringList{u"text text="_s}));
    h.tw.simulateKeystrokes(u"escape");
    QCOMPARE(h.actions.last(), u"escape"_s);
}

// The clear button (×) shows while there is text; its click empties the field (told).
void TestAtramentSearchField::clearButton()
{
    Harness h;
    QVERIFY(!h.node(at::Role::Button, u"Clear"));
    h.tw.simulateTyping(u"x");
    const at::AccessibilityNode *clear = h.node(at::Role::Button, u"Clear");
    QVERIFY(clear);
    QCOMPARE(SearchFieldView::partNamed(u"clear"_s), SearchFieldView::Part::Clear);
    QVERIFY(h.view.read(h.app).partBounds(0, SearchFieldView::Part::Clear));
    h.tw.simulateClick(clear->bounds.center());
    QCOMPARE(h.fieldText(), QString());
    QCOMPARE(h.actions.last(), u"text text="_s);
    QVERIFY(!h.node(at::Role::Button, u"Clear"));
    QVERIFY(!h.view.read(h.app).partBounds(0, SearchFieldView::Part::Clear)); // (gone with it)
    QVERIFY(h.view.read(h.app).input().read(h.app).focusHandle().isFocused(h.window()));
}

QTEST_GUILESS_MAIN(TestAtramentSearchField)
#include "tst_atrament_searchfield.moc"
