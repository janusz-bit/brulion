// The status bar drawn by Atrament (src/app/views/atrament/statusbar.h; docs/ATRAMENT.md "The views in
// Atrament (M3)", step 12, the shell's slice 2): ShellStatusBar's thin bar along wide windows' bottom
// — the sync state with its dot, Vim's mode, the view's position and words, the extensions' texts and
// buttons, the palette's key —, each item on its side in order, capped at its share of the width
// (elided), an empty one leaving no gap; an active item a button asking `activate {id}`; for screen
// readers a group, a button per active item, a text per plain one.
#include "keycaps.h"
#include "pageicons.h"
#include "scene/vectoricon.h"
#include "statusbar.h"
#include "text/fonts.h"
#include "textmeasure.h"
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
        for (const char *file :
             {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "ui/BrulionJetBrainsMono-Regular.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QVariantMap item(const QString &id, const QString &text, const QVariantMap &more = {})
{
    QVariantMap m{{u"id"_s, id}, {u"text"_s, text}};
    m.insert(more);
    return m;
}

// The bar as ShellStatusBar fills it: synced (green dot), Vim's mode; at the end the position, the
// words, an extension's button and the palette's key.
QVariantList usual()
{
    return {item(u"sync"_s, u"zsynchronizowano"_s,
                 {{u"dot"_s, QColor(u"#00aa00"_s)}, {u"active"_s, true}, {u"share"_s, 0.5}}),
            item(u"vim"_s, u"-- WSTAWIANIE --"_s, {{u"mono"_s, true}, {u"share"_s, 0.33}}),
            item(u"position"_s, u"blok 3 z 12"_s, {{u"mono"_s, true}, {u"end"_s, true}}),
            item(u"words"_s, u"120 słów"_s,
                 {{u"mono"_s, true}, {u"end"_s, true}, {u"share"_s, 0.33}, {u"tooltip"_s, u"120 słów"_s}}),
            item(u"pomodoro"_s, u"25:00"_s,
                 {{u"icon"_s, u"timer"_s},
                  {u"extension"_s, u"Pomodoro.md"_s},
                  {u"active"_s, true},
                  {u"end"_s, true},
                  {u"tooltip"_s, u"Pomodoro: zostało 25 minut"_s}}),
            item(u"palette"_s, u"polecenia"_s,
                 {{u"keys"_s, QStringList{u"Ctrl"_s, u"K"_s}},
                  {u"name"_s, u"Paleta poleceń"_s},
                  {u"active"_s, true},
                  {u"end"_s, true}})};
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<StatusBarView> view;
    QStringList actions;

    explicit Harness(const QVariantMap &look, float width = 1000) : tw(platform->newWindow({width, 24}, 1))
    {
        view = app.newEntity<StatusBarView>(nullptr);
        view.update(app, [this, &look](StatusBarView &v, at::Context<StatusBarView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                const QString extension = args.value(u"extension"_s).toString();
                actions.append(action + u' ' + args.value(u"id"_s).toString()
                               + (extension.isEmpty() ? QString() : u" @"_s + extension));
            };
            v.setLook(StatusBarLook::fromMap(look), cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const StatusBarView &bar() { return view.read(app); }
    void setLook(const QVariantMap &look)
    {
        view.update(app, [&look](StatusBarView &v, at::Context<StatusBarView> &cx) {
            v.setLook(StatusBarLook::fromMap(look), cx);
        });
        tw.settle();
    }
    // The scene's primitives of a kind inside an item.
    template<class P>
    QList<at::Rect> inPart(int index)
    {
        QList<at::Rect> found;
        const at::Rect r = part(index);
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<P>(&p);
                q && q->bounds.left() >= r.left() - 0.5f && q->bounds.right() <= r.right() + 0.5f)
                found.append(q->bounds);
        return found;
    }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int index) { return bar().partBounds(index, StatusBarView::Part::Item).value_or(at::Rect{}); }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name == name)
                return n;
        return nullptr;
    }
};

bool near(at::Pixel p, at::Color c, int tolerance = 24)
{
    const auto close = [tolerance](int a, float b) { return std::abs(a - int(b * 255 + 0.5f)) <= tolerance; };
    return close(p.r, c.r) && close(p.g, c.g) && close(p.b, c.b);
}

} // namespace

class TestAtramentStatusBar : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void itemsOnTheirSides();
    void emptyItemsLeaveNoGap();
    void cappedAtTheirShare();
    void syncDot();
    void activeItemsAsk();
    void accessibility();
    void paletteKeysAsCaps();
    void keyCapsAsBKbd();
    void lineOnTop();
    void partsOfItemsGone();
    void iconAtItsSize();
    void elidedWithinItsShare();
    void monoAndBold();
    void lookFromItsMap();
};

// The start's items from the left in order, the end's ending at the bar's right side in order.
void TestAtramentStatusBar::itemsOnTheirSides()
{
    Harness h({{u"items"_s, usual()}});
    const StatusBarLook look;
    QCOMPARE(h.part(0).left(), look.paddingStart);
    QVERIFY(h.part(1).left() > h.part(0).right());
    for (int i = 2; i < 5; ++i)
        QVERIFY(h.part(i + 1).left() > h.part(i).right());
    QCOMPARE(h.part(5).right(), 1000 - look.paddingEnd);
    QVERIFY(h.part(2).left() > 500);
}

// An item with nothing to show (no text, no icon): no part, no gap.
void TestAtramentStatusBar::emptyItemsLeaveNoGap()
{
    QVariantList items = usual();
    items[1] = item(u"vim"_s, QString(), {{u"mono"_s, true}});
    Harness h({{u"items"_s, items}});
    QVERIFY(!h.bar().partBounds(1, StatusBarView::Part::Item));
    QVERIFY(h.part(2).left() > 500);
}

// A long text: the item no wider than its share of the bar (the sync words: half).
void TestAtramentStatusBar::cappedAtTheirShare()
{
    QVariantList items = usual();
    items[0] = item(u"sync"_s, QString(200, u'ż'), {{u"active"_s, true}, {u"share"_s, 0.5}});
    Harness h({{u"items"_s, items}}, 800);
    QVERIFY2(h.part(0).width() <= 400 + 0.5f, qPrintable(QString::number(h.part(0).width())));
    QVERIFY(h.part(0).width() > 300);
}

// The sync state's dot in its colour before its words.
void TestAtramentStatusBar::syncDot()
{
    Harness h({{u"items"_s, usual()}, {u"background"_s, QColor(u"#000000"_s)}});
    const StatusBarLook look;
    const at::Rect sync = h.part(0);
    const at::Point dot{sync.left() + look.itemPaddingX + look.dotSize / 2, sync.center().y};
    QVERIFY(near(h.tw.pixel(int(dot.x), int(dot.y)), at::rgb(0x00aa00)));
}

// An active item's click asks to activate it (hover tinted); a plain one asks nothing.
void TestAtramentStatusBar::activeItemsAsk()
{
    Harness h({{u"items"_s, usual()}, {u"background"_s, QColor(u"#000000"_s)}, {u"hover"_s, QColor(u"#00ff00"_s)}});
    const at::Point pomodoro{h.part(4).left() + 2, h.part(4).center().y};
    h.tw.simulateMouseMove(pomodoro);
    QVERIFY(near(h.tw.pixel(int(pomodoro.x), int(pomodoro.y)), at::rgb(0x00ff00)));
    h.tw.simulateClick(pomodoro);
    h.tw.simulateClick(h.part(0).center());
    h.tw.simulateClick(h.part(2).center()); // the position: plain
    h.tw.simulateClick(h.part(5).center());
    QCOMPARE(h.actions, (QStringList{u"activate pomodoro @Pomodoro.md"_s, u"activate sync"_s, u"activate palette"_s}));
}

// A group named by the look's label, a button per active item (its tooltip its description), a
// text per plain one.
void TestAtramentStatusBar::accessibility()
{
    Harness h({{u"items"_s, usual()}, {u"label"_s, u"Pasek stanu"_s}});
    QVERIFY(h.node(at::Role::Group, u"Pasek stanu"));
    const at::AccessibilityNode *pomodoro = h.node(at::Role::Button, u"25:00");
    QVERIFY(pomodoro);
    QVERIFY(pomodoro->description == u"Pomodoro: zostało 25 minut");
    QVERIFY(h.node(at::Role::Button, u"zsynchronizowano"));
    QVERIFY(h.node(at::Role::Text, u"120 słów"));
    QVERIFY(h.node(at::Role::Text, u"120 słów")->description.empty()); // (a tooltip saying its words again)
    QVERIFY(h.node(at::Role::Button, u"Paleta poleceń"));              // (its name, not its words)
    QVERIFY(!h.node(at::Role::Button, u"polecenia"));
}

// The palette's key as BKbd's caps (a cap per key, the caps' fill) before its words, the item
// wide enough for both.
void TestAtramentStatusBar::paletteKeysAsCaps()
{
    Harness h({{u"items"_s, usual()}, {u"background"_s, QColor(u"#000000"_s)}, {u"keyFill"_s, QColor(u"#ff0000"_s)}});
    const StatusBarLook look;
    const at::Rect palette = h.part(5);
    const at::Point cap{palette.left() + look.itemPaddingX + 4, palette.center().y};
    QVERIFY(near(h.tw.pixel(int(cap.x), int(cap.y)), at::rgb(0xff0000)));
    QVERIFY(!near(h.tw.pixel(int(palette.right() - look.itemPaddingX - 1), int(cap.y)), at::rgb(0xff0000)));
    QVERIFY2(palette.width() > 2 * look.keyHeight + 40, qPrintable(QString::number(palette.width())));
    QVERIFY(!h.node(at::Role::Text, u"Ctrl+K")); // (the button's name tells it)
    // BKbd's small caps: "Ctrl" in the smallest words less 1 and 4 px sides, "K" as wide as tall.
    QList<at::Rect> caps;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == at::rgb(0xff0000))
            caps.append(q->bounds);
    QCOMPARE(caps.size(), 2);
    const float ctrl = textmeasure::advanceOf(h.app, *h.platform, u"Ctrl", look.tokens.textXs - 1, true);
    QVERIFY2(std::abs(caps.at(0).width() - (ctrl + 2 * 4)) < 0.5f,
             qPrintable(QString::number(caps.at(0).width()) + u" / "_s + QString::number(ctrl)));
    QCOMPARE(caps.at(1).width(), look.keyHeight);
    QCOMPARE(caps.at(0).height(), look.keyHeight);
}

void TestAtramentStatusBar::lookFromItsMap()
{
    const StatusBarLook defaults;
    const StatusBarLook look =
            StatusBarLook::fromMap({{u"background"_s, QColor(u"#101010"_s)},
                                    {u"dotSize"_s, 8},
                                    {u"theme"_s, QVariantMap{{u"fontMono"_s, u"Brulion JetBrains Mono"_s}}}});
    QCOMPARE(look.background, at::rgb(0x101010));
    QCOMPARE(look.dotSize, 8.0f);
    QCOMPARE(look.paddingStart, defaults.paddingStart);
    QVERIFY(look.tokens.fontMono == u"Brulion JetBrains Mono");
    QVERIFY(look.items.empty());
    const StatusBarItem i = StatusBarItem::fromMap(item(u"x"_s, u"y"_s, {{u"end"_s, true}, {u"share"_s, 0.4}}));
    QVERIFY(i.end && !i.active && !i.dot);
    QCOMPARE(i.share, 0.4f);
    QVERIFY(i.name.isEmpty() && i.keys.empty() && i.extension.isEmpty());
    QCOMPARE(StatusBarView::partNamed(u"item"_s), StatusBarView::Part::Item); // (its only part)
}

// keycaps.h as BKbd: a cap as wide as its key's words and BKbd's sides (its frame in them), at least
// as wide as tall, 3 px apart; its frame heavier at the bottom (2 px).
namespace {
struct CapsView {
    KeyCapLook look{at::rgb(0xff0000), at::rgb(0x00ff00), at::rgb(0xffffff), 16, 10, 4};
    explicit CapsView(at::Context<CapsView> &) { }
    at::AnyElement render(at::Window &, at::Context<CapsView> &)
    {
        return at::div()
                .sizeFull()
                .bg(at::rgb(0))
                .flexCol()
                .itemsStart()
                .p(10)
                .child(keyCaps({u"Ctrl"_s, u"K"_s}, look));
    }
};
} // namespace

void TestAtramentStatusBar::keyCapsAsBKbd()
{
    auto platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw = platform->newWindow({200, 60}, 1);
    at::Entity<CapsView> caps = app.newEntity<CapsView>();
    app.openWindow(tw, caps);
    at::Window &window = *app.windows().front();
    window.setAccessibilityEnabled(true);
    tw.settle();
    const float ctrl = textmeasure::advanceOf(app, *platform, u"Ctrl", 10, true);
    QVERIFY(ctrl > 10);
    const at::AccessibilityNode *named = nullptr;
    for (const at::AccessibilityNode *n : window.accessibilityTree().nodes())
        if (n->name == u"Ctrl+K")
            named = n;
    QVERIFY(named);
    // "Ctrl" and its sides, 3 px, "K" as wide as the cap is tall (its words narrower).
    QVERIFY2(std::abs(named->bounds.width() - (ctrl + 2 * 4 + 3 + 16)) < 0.5f,
             qPrintable(QString::number(named->bounds.width()) + u" / "_s + QString::number(ctrl)));
    QCOMPARE(named->bounds.height(), 16.0f);
    // The frame: 1 px on the sides, 2 px at the bottom (a key cap's edge).
    const int x = 10 + 6;
    QVERIFY(near(tw.pixel(x, 10 + 16 - 1), at::rgb(0x00ff00)));
    QVERIFY(near(tw.pixel(x, 10 + 16 - 2), at::rgb(0x00ff00)));
    QVERIFY(near(tw.pixel(x, 10 + 16 - 3), at::rgb(0xff0000)));
    QVERIFY(near(tw.pixel(x, 10), at::rgb(0x00ff00)));
    QVERIFY(near(tw.pixel(x, 11), at::rgb(0xff0000)));
}

// The line along the bar's top, side to side, a pixel tall; none where the theme draws no pane lines
// (the host's colour transparent).
void TestAtramentStatusBar::lineOnTop()
{
    QVariantMap look{{u"items"_s, usual()}, {u"background"_s, QColor(u"#000000"_s)}, {u"line"_s, QColor(u"#ff0000"_s)}};
    Harness h(look);
    QVERIFY(near(h.tw.pixel(0, 0), at::rgb(0xff0000)));
    QVERIFY(near(h.tw.pixel(999, 0), at::rgb(0xff0000)));
    QVERIFY(near(h.tw.pixel(500, 1), at::rgb(0)));
    look[u"line"_s] = QColor(Qt::transparent);
    h.setLook(look);
    QVERIFY(near(h.tw.pixel(500, 0), at::rgb(0)));
}

// An item gone (its words empty now): its part goes with it.
void TestAtramentStatusBar::partsOfItemsGone()
{
    Harness h({{u"items"_s, usual()}});
    QVERIFY(h.bar().partBounds(1, StatusBarView::Part::Item));
    QVariantList items = usual();
    items[1] = item(u"vim"_s, QString());
    h.setLook({{u"items"_s, items}});
    QVERIFY(!h.bar().partBounds(1, StatusBarView::Part::Item));
}

// An extension's icon at the small icons' size less 2 (ShellStatusBar's: Theme.iconSizeSm − 2).
void TestAtramentStatusBar::iconAtItsSize()
{
    Harness h({{u"items"_s, usual()}});
    const auto icon = editor::atr::pageIcon(u"timer"_s);
    QVERIFY(icon);
    // (The icons are strokes: their fill is empty.)
    const at::Rect drawn = icon->outline(StatusBarLook{}.tokens.iconSizeSm - 2)->stroke.bounds;
    QVERIFY(drawn.width() > 0);
    const QList<at::Rect> paths = h.inPart<at::PathPrimitive>(4);
    QVERIFY(!paths.isEmpty());
    QCOMPARE(paths.first().width(), drawn.width());
    QCOMPARE(paths.first().height(), drawn.height());
}

// A text longer than the item's share: elided inside it, no glyph past its end.
void TestAtramentStatusBar::elidedWithinItsShare()
{
    const QVariantList items{item(u"sync"_s, QString(200, u'ż'), {{u"active"_s, true}, {u"share"_s, 0.5}})};
    Harness h({{u"items"_s, items}}, 800);
    const at::Rect sync = h.part(0);
    int inside = 0, past = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p))
            ++(g->bounds.right() > sync.right() ? past : inside);
    QVERIFY(inside > 10);
    QCOMPARE(past, 0);
}

// Mono items in the theme's mono font ("iiii" wider than in the UI font), bold ones bold ("mmmm"
// wider).
void TestAtramentStatusBar::monoAndBold()
{
    // (The theme's UI font named: a fallback family's first face is taken whatever the weight.)
    const QVariantMap theme{{u"fontUi"_s, u"Brulion Inter"_s}, {u"fontMono"_s, u"Brulion JetBrains Mono"_s}};
    const QVariantList items{item(u"plain"_s, u"iiii"_s), item(u"mono"_s, u"iiii"_s, {{u"mono"_s, true}}),
                             item(u"bold"_s, u"mmmm"_s, {{u"bold"_s, true}}), item(u"regular"_s, u"mmmm"_s)};
    Harness h({{u"items"_s, items}, {u"theme"_s, theme}});
    QVERIFY2(h.part(1).width() > h.part(0).width() + 4,
             qPrintable(QString::number(h.part(1).width()) + u" / "_s + QString::number(h.part(0).width())));
    QVERIFY2(h.part(2).width() > h.part(3).width(),
             qPrintable(QString::number(h.part(2).width()) + u" / "_s + QString::number(h.part(3).width())));
    // (Mono without the theme's mono font: the UI font.)
    Harness none({{u"items"_s, items}, {u"theme"_s, QVariantMap{{u"fontUi"_s, u"Brulion Inter"_s}}}});
    QCOMPARE(none.part(1).width(), none.part(0).width());
}

QTEST_GUILESS_MAIN(TestAtramentStatusBar)
#include "tst_atrament_statusbar.moc"
