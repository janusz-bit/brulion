// The command palette drawn by Atrament (src/app/views/atrament/palette.h; docs/ATRAMENT.md "The views
// in Atrament (M3)", step 12, the shell's slice 4): BPalette's content over its PaletteFilter — the
// field (its query told), the rows (their icon or emoji, their marked title, their subtitle, their
// shortcut's caps, the current one raised), the keys and the pointer asking `current` and
// `activate`, the empty state, the hints, the height told, the screen reader's tree, full screen
// (a back button, two-line rows) and the new look (the groups' heads, the Enter cap).
#include "pageicons.h"
#include "palette.h"
#include "text/fonts.h"
#include "ui/testplatform.h"
#include "uimodels.h"

#include <QTest>

#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::ui::PaletteFilter;
using namespace Qt::StringLiterals;
namespace at = brulion::atrament;

namespace {

std::shared_ptr<at::FontCollection> loadFonts()
{
    static std::shared_ptr<at::FontCollection> fonts = [] {
        auto f = std::make_shared<at::FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        for (const char *file : {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "BrulionEmoji.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

QVariant item(const QString &title, const QVariantMap &more = {})
{
    QVariantMap m{{u"title"_s, title}};
    m.insert(more);
    return m;
}

// The quick switcher's pages and a command with its shortcut.
QVariantList usual()
{
    return {item(u"Dom"_s), item(u"Żółw"_s, {{u"subtitle"_s, u"Zwierzęta"_s}, {u"icon"_s, u"turtle"_s}}),
            item(u"Zebra"_s, {{u"emoji"_s, u"🦓"_s}, {u"shortcut"_s, u"Ctrl+Z"_s}})};
}

QVariantMap baseLook()
{
    return {{u"placeholder"_s, u"Przejdź do strony…"_s},
            {u"emptyTitle"_s, u"Nie znaleziono stron"_s},
            {u"emptyDescription"_s, u"Spróbuj innego słowa."_s},
            {u"label"_s, u"Wyniki"_s},
            {u"closeLabel"_s, u"Zamknij"_s},
            {u"hintNavigate"_s, u"nawigacja"_s},
            {u"hintOpen"_s, u"otwórz"_s},
            {u"hintClose"_s, u"zamknij"_s},
            {u"mark"_s, QColor(0x0c, 0x6a, 0xa3)},
            {u"listRoom"_s, 420},
            {u"rowHeight"_s, 34},
            {u"rowHeightTwoLine"_s, 48},
            {u"fieldHeight"_s, 52},
            {u"hintsHeight"_s, 34}};
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    PaletteFilter filter;
    at::Entity<PaletteView> view;
    QVariantMap look = baseLook();
    QList<QVariantMap> asked; // {action, …args}
    float told = 0;
    int tellings = 0; // (how many times the height was told)

    explicit Harness(const QVariantList &items, const QVariantMap &more = {}, at::Size size = {640, 800})
        : tw(platform->newWindow(size, 1))
    {
        filter.setItems(items);
        look.insert(more);
        view = app.newEntity<PaletteView>(&filter);
        view.update(app, [this](PaletteView &v, at::Context<PaletteView> &cx) {
            v.onAction = [this](const QString &action, QVariantMap args) {
                args.insert(u"action"_s, action);
                asked << args;
            };
            v.onContentHeight = [this](float h) {
                told = h;
                ++tellings;
            };
            v.setLook(PaletteLook::fromMap(look), cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    // The host's part: the look again (its query, its current row).
    void set(const QString &key, const QVariant &value)
    {
        look.insert(key, value);
        view.update(app, [this](PaletteView &v, at::Context<PaletteView> &cx) {
            v.setLook(PaletteLook::fromMap(look), cx);
        });
        tw.settle();
    }
    // What the host does with an action: the query into the filter, the current row into the look.
    void follow()
    {
        const QVariantMap last = asked.isEmpty() ? QVariantMap() : asked.last();
        if (last.value(u"action"_s) == u"query"_s) {
            filter.setQuery(last.value(u"text"_s).toString());
            set(u"query"_s, last.value(u"text"_s));
            set(u"current"_s, 0);
        } else if (last.value(u"action"_s) == u"current"_s) {
            set(u"current"_s, last.value(u"row"_s));
        }
    }
    QVariantMap lastAsked() const { return asked.isEmpty() ? QVariantMap() : asked.last(); }
    at::Window &window() { return *app.windows().front(); }
    at::Rect row(int index) { return view.read(app).partBounds(index, PaletteView::Part::Row).value_or(at::Rect{}); }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name == name)
                return n;
        return nullptr;
    }
    QString dump() { return str(window().accessibilityTree().dump()); }
    // The first rectangle filled with `color`, the first framed in it.
    const at::Quad *quad(at::Color color)
    {
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background == at::Background::solid(color))
                return q;
        return nullptr;
    }
    const at::Quad *quadOutlined(at::Color color)
    {
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->borderColor == color)
                return q;
        return nullptr;
    }
    // Vector paths (icons) drawn in `color` inside `r`.
    int paths(at::Color color, at::Rect r)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::PathPrimitive>(&p);
                g && g->color == color && r.contains(g->bounds.center()))
                ++n;
        return n;
    }
    // The lines of glyphs drawn in `color` inside `r`: their middles, top to bottom (glyphs whose
    // middles are within 8 px of each other are one line — descenders and accents differ).
    QList<float> glyphTops(at::Color color, at::Rect r)
    {
        QList<float> middles;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && g->color == color && r.contains(g->bounds.center()))
                middles << g->bounds.center().y;
        std::sort(middles.begin(), middles.end());
        QList<float> lines;
        for (const float m : middles)
            if (lines.isEmpty() || m - lines.last() > 8)
                lines << m;
        return lines;
    }
    // Glyphs drawn in `color` inside `r`.
    int glyphs(at::Color color, at::Rect r)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
                g && g->color == color && r.contains(g->bounds.center()))
                ++n;
        return n;
    }
};

} // namespace

class TestAtramentPalette : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }

    void rowsForAScreenReader()
    {
        // The results a list of rows named by their title and subtitle, a shortcut their
        // description, the first one current; the field named by its placeholder.
        Harness h(usual());
        QVERIFY2(h.node(at::Role::List, u"Wyniki"), qPrintable(h.dump()));
        const at::AccessibilityNode *dom = h.node(at::Role::ListItem, u"Dom");
        QVERIFY2(dom && dom->states.selected, qPrintable(h.dump()));
        QVERIFY2(h.node(at::Role::ListItem, u"Żółw, Zwierzęta"), qPrintable(h.dump()));
        const at::AccessibilityNode *zebra = h.node(at::Role::ListItem, u"Zebra");
        QVERIFY2(zebra && !zebra->states.selected, qPrintable(h.dump()));
        QCOMPARE(str(zebra->description), u"Ctrl+Z"_s);
        QVERIFY2(h.node(at::Role::TextInput, u"Przejdź do strony…"), qPrintable(h.dump()));
        // One line each (floating), as tall as BListItem's.
        QCOMPARE(h.row(1).height(), 34.0f);
        QVERIFY(h.row(0).bottom() <= h.row(1).top());
    }

    void typingTellsTheQueryAndTheMatchesAreMarked()
    {
        Harness h(usual());
        // A search field for the keyboard: every letter as typed, no word predictions held back.
        QCOMPARE(h.tw.inputHandler()->purpose(), at::InputHandler::Purpose::Search);
        h.tw.simulateTyping(u"zolw");
        QCOMPARE(h.lastAsked().value(u"action"_s).toString(), u"query"_s);
        QCOMPARE(h.lastAsked().value(u"text"_s).toString(), u"zolw"_s);
        h.follow();
        QCOMPARE(h.filter.count(), 1);
        // "Żółw": its four characters in the mark's colour (bold), its subtitle not.
        QCOMPARE(h.glyphs(at::rgb(0x0c6aa3), h.row(0)), 4);
        // The host's query given back is not told again.
        const qsizetype before = h.asked.size();
        h.set(u"query"_s, u"zolw"_s);
        QCOMPARE(h.asked.size(), before);
        // Its clear button empties the field: told.
        const at::AccessibilityNode *clear = h.node(at::Role::Button, u"Clear");
        QVERIFY2(clear, qPrintable(h.dump()));
        QVERIFY(h.tw.simulateClick(clear->bounds.center()));
        QCOMPARE(h.lastAsked().value(u"text"_s).toString(), QString());
    }

    void keysMoveTheCurrentRowAndEnterActivates()
    {
        Harness h(usual());
        QVERIFY(h.tw.simulateKeystrokes(u"down"));
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 1);
        h.follow();
        QVERIFY(h.node(at::Role::ListItem, u"Żółw, Zwierzęta")->states.selected);
        QVERIFY(h.tw.simulateKeystrokes(u"ctrl-n"));
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 2);
        h.follow();
        QVERIFY(h.tw.simulateKeystrokes(u"down")); // (wraps)
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 0);
        h.follow();
        QVERIFY(h.tw.simulateKeystrokes(u"up"));
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 2);
        QVERIFY(h.tw.simulateKeystrokes(u"ctrl-p"));
        QCOMPARE(h.lastAsked().value(u"action"_s).toString(), u"current"_s);
        h.set(u"current"_s, 1);
        QVERIFY(h.tw.simulateKeystrokes(u"enter"));
        QCOMPARE(h.lastAsked().value(u"action"_s).toString(), u"activate"_s);
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 1);
        // A key the palette does not take is the popup's (Escape closes it there).
        QVERIFY(!h.tw.simulateKeystrokes(u"escape"));
        // Enter at once: the first row.
        Harness first(usual());
        QVERIFY(first.tw.simulateKeystrokes(u"enter"));
        QCOMPARE(first.lastAsked().value(u"action"_s).toString(), u"activate"_s);
        QCOMPARE(first.lastAsked().value(u"row"_s).toInt(), 0);
    }

    void theFieldAndTheHostsQuery()
    {
        Harness h(usual());
        // The field named by its placeholder for a screen reader; its place known (row 0).
        QVERIFY2(h.node(at::Role::TextInput, u"Przejdź do strony…"), qPrintable(h.dump()));
        QVERIFY(h.view.read(h.app).partBounds(0, PaletteView::Part::Field));
        // The host's query goes into the field — not told back.
        const int asked = int(h.asked.size());
        h.set(u"query"_s, u"dom"_s);
        QCOMPARE(str(h.view.read(h.app).input().read(h.app).text()), u"dom"_s);
        QCOMPARE(int(h.asked.size()), asked);
        // A current row out of range (rows gone) is no harm.
        h.set(u"current"_s, 3);
        h.set(u"current"_s, -1);
        QCOMPARE(h.view.read(h.app).currentRow(), -1);
    }

    void theHeightToldOncePerChange()
    {
        Harness h(usual());
        const int tellings = h.tellings;
        QVERIFY(tellings >= 1);
        h.tw.settle();
        h.set(u"hover"_s, QColor(0x12, 0x34, 0x56)); // (drawn again, the same height)
        QCOMPARE(h.tellings, tellings);
        h.filter.setQuery(u"zolw"_s); // (one row: lower)
        h.tw.settle();
        QCOMPARE(h.tellings, tellings + 1);
    }

    void oneRowAtLeastAndFullScreenPages()
    {
        // A room smaller than a row still shows one.
        Harness tight(usual(), {{u"listRoom"_s, 10}});
        QCOMPARE(tight.view.read(tight.app).listHeight(), 12.0f + 34);
        // Full screen the list takes the window: Page Down moves by the rows of 420 px, whatever
        // the room the floating panel had.
        QVariantList many;
        for (int i = 0; i < 40; ++i)
            many << item(u"Strona %1"_s.arg(i));
        Harness full(many, {{u"fullScreen"_s, true}, {u"listRoom"_s, 100}});
        QVERIFY(full.tw.simulateKeystrokes(u"pagedown"));
        QCOMPARE(full.lastAsked().value(u"row"_s).toInt(), 12);
    }

    void aRowsWordsInPlace()
    {
        const at::Color ink = at::rgb(0x101112), muted = at::rgb(0x6a6b6c);
        const QVariantList items{item(u"Bardzo długi tytuł strony, który nie mieści się w jednym wierszu palety ani "
                                      u"w dwóch, bo ciągnie się i ciągnie przez całą szerokość okna i jeszcze dalej"_s),
                                 item(u"Żółw"_s, {{u"subtitle"_s, u"Zwierzęta"_s}})};
        const QVariantMap colours{{u"text"_s, QColor(0x10, 0x11, 0x12)}, {u"muted"_s, QColor(0x6a, 0x6b, 0x6c)}};
        Harness h(items, colours);
        // A long title stays one line.
        QCOMPARE(h.glyphTops(ink, h.row(0)).size(), 1);
        // Floating: the subtitle after the title, on its line.
        QCOMPARE(h.glyphTops(muted, h.row(1)).size(), 1);
        QVERIFY(std::abs(h.glyphTops(muted, h.row(1)).first() - h.glyphTops(ink, h.row(1)).first()) < 3);
        // The new look: under it.
        QVariantMap newLook = colours;
        newLook.insert(u"newLook"_s, true);
        Harness under(items, newLook);
        QVERIFY(under.glyphTops(muted, under.row(1)).first() > under.glyphTops(ink, under.row(1)).first() + 8);
        // A long subtitle gives way: cut at the row's end, never past it.
        Harness longSubtitle({item(u"Dom"_s, {{u"subtitle"_s, QString(u"Projekty / Remont / "_s.repeated(12))}})},
                             colours);
        const at::Rect list{{0, 53}, {640, longSubtitle.told - 34 - 53}}; // (between the field and the hints)
        QCOMPARE(longSubtitle.glyphs(muted, longSubtitle.row(0)), longSubtitle.glyphs(muted, list));
    }

    void theNewLooksExtrasOnlyWhereTheyBelong()
    {
        // The field's scope and its keys are a keyboard's: none on a touch screen; "> only
        // commands" is the new look's, not today's.
        const QVariantMap caps{{u"keyText"_s, QColor(0x12, 0x34, 0x56)},
                               {u"scope"_s, u"Polecenia"_s},
                               {u"scopeKeys"_s, u"Ctrl+K"_s},
                               {u"hintCommands"_s, u"tylko polecenia"_s}};
        const at::Color keys = at::rgb(0x123456);
        const at::Rect field{{0, 0}, {640, 52}};
        QVariantMap newLook = caps;
        newLook.insert(u"newLook"_s, true);
        Harness desk(usual(), newLook);
        QVERIFY(desk.glyphs(keys, field) > 0);
        QVariantMap touch = newLook;
        touch.insert(u"theme"_s, QVariantMap{{u"touch"_s, true}});
        Harness phone(usual(), touch);
        QCOMPARE(phone.glyphs(keys, field), 0);
        // The hints: today's three (↑ ↓, Enter, Esc) — the ">" too in the new look.
        const auto hintCaps = [&](Harness &h) { return h.glyphs(keys, at::Rect{{0, h.told - 34}, {640, 34}}); };
        Harness today(usual(), caps);
        QVariantMap plain = caps;
        plain.remove(u"hintCommands"_s);
        Harness todayPlain(usual(), plain);
        QCOMPARE(hintCaps(today), hintCaps(todayPlain));
        QVERIFY(hintCaps(desk) > hintCaps(today));
    }

    void pagesOfManyRows()
    {
        QVariantList many;
        for (int i = 0; i < 40; ++i)
            many << item(u"Strona %1"_s.arg(i));
        Harness h(many);
        // The list holds as many whole rows as fit the room: 12 of 34 px and its 6-px margins.
        QCOMPARE(h.view.read(h.app).listHeight(), 12.0f + 12 * 34);
        QVERIFY(h.tw.simulateKeystrokes(u"pagedown"));
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 12);
        h.follow();
        // The current row brought into sight: under the field, above the list's end.
        QVERIFY(h.row(12).top() >= 52 + 1 - 0.5f);
        QVERIFY2(h.row(12).bottom() <= 52 + 1 + h.view.read(h.app).listHeight() + 0.5f,
                 qPrintable(
                         u"row 12 %1–%2, row 0 %3"_s.arg(h.row(12).top()).arg(h.row(12).bottom()).arg(h.row(0).top())));
        QVERIFY(h.tw.simulateKeystrokes(u"pageup"));
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 0);
        h.follow();
        QVERIFY(h.row(0).top() >= 52 + 1 - 0.5f); // (back in sight)
    }

    void thePointer()
    {
        Harness h(usual());
        QVERIFY(h.tw.simulateMouseMove(h.row(2).center()));
        QCOMPARE(h.lastAsked().value(u"action"_s).toString(), u"current"_s);
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 2);
        h.follow();
        QVERIFY(h.tw.simulateClick(h.row(2).center()));
        QCOMPARE(h.lastAsked().value(u"action"_s).toString(), u"activate"_s);
        QCOMPARE(h.lastAsked().value(u"row"_s).toInt(), 2);
    }

    void nothingFound()
    {
        Harness h(usual());
        h.filter.setQuery(u"qqq"_s);
        h.tw.settle();
        QCOMPARE(h.filter.count(), 0);
        QVERIFY2(!h.node(at::Role::List, u"Wyniki"), qPrintable(h.dump()));
        const at::AccessibilityNode *empty = h.node(at::Role::Text, u"Nie znaleziono stron");
        QVERIFY2(empty, qPrintable(h.dump()));
        QCOMPARE(str(empty->description), u"Spróbuj innego słowa."_s);
        QVERIFY(!h.tw.simulateKeystrokes(u"enter") || h.lastAsked().value(u"action"_s) != u"activate"_s);
        QCOMPARE(h.view.read(h.app).listHeight(), 0.0f); // (no list)
        // Its description drawn under the title (the muted words between the field and the hints);
        // none without one.
        const auto between = [&h] { return at::Rect{{0, 53}, {640, h.told - 34 - 53}}; };
        QVERIFY(h.glyphs(at::rgb(0x6e7781), between()) > 0);
        h.set(u"emptyDescription"_s, QString());
        QCOMPARE(h.glyphs(at::rgb(0x6e7781), between()), 0);
    }

    void itsHeightTold()
    {
        // The search row, a hairline, the list (its rows and margins), the hints.
        Harness h(usual());
        QCOMPARE(h.told, 52.0f + 1 + (12 + 3 * 34) + 34);
        // On a touch screen no hints.
        Harness touch(usual(), {{u"theme"_s, QVariantMap{{u"touch"_s, true}}}});
        QCOMPARE(touch.told, 52.0f + 1 + (12 + 3 * 34));
        // Many rows: the room's whole rows.
        QVariantList many;
        for (int i = 0; i < 40; ++i)
            many << item(u"Strona %1"_s.arg(i));
        Harness long_(many);
        QCOMPARE(long_.told, 52.0f + 1 + (12 + 12 * 34) + 34);
    }

    void fullScreen()
    {
        // A phone: a back button for the search icon, two-line rows with a subtitle.
        Harness h(usual(), {{u"fullScreen"_s, true}}, {412, 915});
        QCOMPARE(h.row(1).height(), 48.0f);
        QCOMPARE(h.row(0).height(), 34.0f);
        const at::AccessibilityNode *back = h.node(at::Role::Button, u"Zamknij");
        QVERIFY2(back, qPrintable(h.dump()));
        QVERIFY(h.tw.simulateClick(back->bounds.center()));
        QCOMPARE(h.lastAsked().value(u"action"_s).toString(), u"close"_s);
    }

    void theNewLook()
    {
        // Grouped under their heads with their counts; two-line rows; the current row's Enter.
        QVariantList items{
                item(u"Remont mieszkania"_s, {{u"subtitle"_s, u"Projekty"_s}, {u"group"_s, u"Strony"_s}}),
                item(u"Szukaj w notatkach"_s, {{u"group"_s, u"Polecenia"_s}, {u"shortcut"_s, u"Ctrl+Shift+F"_s}}),
                item(u"Utwórz stronę"_s, {{u"group"_s, u"Polecenia"_s}})};
        Harness h(items, {{u"newLook"_s, true},
                          {u"scope"_s, u"Strony, bloki i polecenia"_s},
                          {u"scopeKeys"_s, u"Ctrl+K"_s},
                          {u"hintCommands"_s, u"tylko polecenia"_s}});
        QVERIFY2(h.node(at::Role::Heading, u"Strony"), qPrintable(h.dump()));
        QVERIFY2(h.node(at::Role::Heading, u"Polecenia"), qPrintable(h.dump()));
        // Each head's count for a screen reader too.
        QCOMPARE(str(h.node(at::Role::Heading, u"Strony")->description), u"1"_s);
        QCOMPARE(str(h.node(at::Role::Heading, u"Polecenia")->description), u"2"_s);
        QCOMPARE(h.row(0).height(), 48.0f);               // (its subtitle under its title)
        QVERIFY(h.row(1).top() > h.row(0).bottom() + 20); // (a head between the groups)
        QVERIFY(h.row(2).top() - h.row(1).bottom() < 1);  // (none inside a group)
    }
    void aRowWithoutItsGroupIsInTheCallers()
    {
        // The switcher's pages (no group of their own) under the look's "Strony", its extra row
        // under its own "Polecenia".
        QVariantList items{item(u"Dom"_s), item(u"Domek"_s),
                           item(u"Utwórz stronę „dom”"_s, {{u"group"_s, u"Polecenia"_s}})};
        Harness h(items, {{u"newLook"_s, true}, {u"group"_s, u"Strony"_s}});
        QVERIFY2(h.node(at::Role::Heading, u"Strony"), qPrintable(h.dump()));
        QVERIFY2(h.node(at::Role::Heading, u"Polecenia"), qPrintable(h.dump()));
        QVERIFY(h.row(1).top() - h.row(0).bottom() < 1);                    // (one group)
        QVERIFY(h.row(2).top() > h.row(1).bottom() + 20);                   // (the next one's head)
        QCOMPARE(h.view.read(h.app).listHeight(), 12.0f + 3 * 34 + 2 * 28); // (both heads counted)
        // A head counts the rows under it, up to the next head.
        QVariantList mixed{item(u"A"_s, {{u"group"_s, u"Strony"_s}}), item(u"B"_s, {{u"group"_s, u"Polecenia"_s}}),
                           item(u"C"_s, {{u"group"_s, u"Strony"_s}}), item(u"D"_s, {{u"group"_s, u"Strony"_s}})};
        Harness m(mixed, {{u"newLook"_s, true}});
        QStringList counts;
        for (const at::AccessibilityNode *n : m.window().accessibilityTree().nodes())
            if (n->role == at::Role::Heading)
                counts << str(n->name) + u' ' + str(n->description);
        QCOMPARE(counts, (QStringList{u"Strony 1"_s, u"Polecenia 1"_s, u"Strony 2"_s}));
        // Today's look: no heads.
        h.set(u"newLook"_s, false);
        QVERIFY2(!h.node(at::Role::Heading, u"Strony"), qPrintable(h.dump()));
        QCOMPARE(h.view.read(h.app).listHeight(), 12.0f + 3 * 34);
    }
    void noEnterCapOnATouchScreen()
    {
        // The new look's Enter cap on the current row is a keyboard's: none on a touch screen.
        const QVariantMap caps{{u"keyText"_s, QColor(0x12, 0x34, 0x56)}, {u"newLook"_s, true}};
        Harness keys(usual(), caps);
        QCOMPARE(keys.glyphs(at::rgb(0x123456), keys.row(0)), 5);
        QVariantMap onTouch = caps;
        onTouch.insert(u"theme"_s, QVariantMap{{u"touch"_s, true}});
        Harness touch(usual(), onTouch);
        QCOMPARE(touch.glyphs(at::rgb(0x123456), touch.row(0)), 0);
    }
    void theNewLooksFooterAndCurrentIcon()
    {
        // DESIGN.md's palette: the hints on the sunken layer (Layer 2) inside the panel's frame and
        // its rounded corners, no hairline over them; the current row's icon in the accent.
        const QVariantMap colours{{u"sunken"_s, QColor(0x14, 0x14, 0x17)},
                                  {u"accent"_s, QColor(0xff, 0x8a, 0x78)},
                                  {u"text"_s, QColor(0xed, 0xed, 0xf0)},
                                  {u"border"_s, QColor(0x26, 0x26, 0x2b)},
                                  {u"panelRadius"_s, 14}};
        const QVariantMap page{{u"icon"_s, u"file-text"_s}};
        const QVariantList pages{item(u"Dom"_s, page), item(u"Domek"_s, page)};
        QVariantMap newLook = colours;
        newLook.insert(u"newLook"_s, true);
        Harness h(pages, newLook);
        const at::Quad *footer = h.quad(at::rgb(0x141417));
        QVERIFY(footer);
        QCOMPARE(footer->bounds.left(), 1.0f); // (inside the panel's frame)
        QCOMPARE(footer->bounds.right(), 639.0f);
        QCOMPARE(footer->bounds.bottom(), h.told - 1);
        QCOMPARE(footer->bounds.height(), 33.0f); // (the hints' 34 less the frame)
        QCOMPARE(footer->cornerRadii.bottomLeft, 13.0f);
        QCOMPARE(footer->cornerRadii.topLeft, 0.0f);
        QCOMPARE(footer->borderWidths.top, 0.0f);          // (no hairline over it)
        QVERIFY(h.paths(at::rgb(0xff8a78), h.row(0)) > 0); // (the current row's icon)
        QCOMPARE(h.paths(at::rgb(0xff8a78), h.row(1)), 0);
        // Today's look: the hints on the panel under a hairline, the current icon in the text's.
        Harness old(pages, colours);
        QVERIFY(!old.quad(at::rgb(0x141417)));
        const at::Quad *hints = old.quadOutlined(at::rgb(0x26262b));
        QVERIFY(hints && hints->borderWidths.top == 1 && hints->bounds.bottom() == old.told);
        QCOMPARE(old.paths(at::rgb(0xff8a78), old.row(0)), 0);
        QVERIFY(old.paths(at::rgb(0xededf0), old.row(0)) > 0);
    }
};

QTEST_MAIN(TestAtramentPalette)
#include "tst_atrament_palette.moc"
