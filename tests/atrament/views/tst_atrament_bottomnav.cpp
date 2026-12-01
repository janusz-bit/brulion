// The phone's bottom navigation drawn by Atrament (src/app/views/atrament/bottomnav.h; docs/ATRAMENT.md
// "The views in Atrament (M3)", step 12, the shell's first slice): ShellBottomNav's floating capsule —
// its views' tabs and the extensions' buttons, the current one an accent pill with its name, the
// others its icon in at least a touch target's width —, drawn headless on Atrament's test platform:
// a tap asks to open a view (the current Journal: today), an extension's button to run it; for
// screen readers a tab list, each tab named, the current one selected.
#include "bottomnav.h"
#include "pageicons.h"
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
        for (const char *file :
             {"ui/BrulionInter-Regular.ttf", "ui/BrulionInter-Bold.ttf", "ui/BrulionJetBrainsMono-Regular.ttf"})
            f->addFontFile(dir + file);
        f->setFallbackFamilies({u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QVariantMap item(const QString &id, const QString &title, const QString &icon, bool current,
                 const QVariantMap &more = {})
{
    QVariantMap m{{u"id"_s, id}, {u"title"_s, title}, {u"icon"_s, icon}, {u"current"_s, current}};
    m.insert(more);
    return m;
}

QVariantList fiveViews(const QString &current)
{
    QVariantList out;
    for (const auto &[id, title, icon] :
         {std::tuple{u"journals"_s, u"Dziennik"_s, u"book-open"_s}, std::tuple{u"allPages"_s, u"Strony"_s, u"files"_s},
          std::tuple{u"search"_s, u"Szukaj"_s, u"search"_s}, std::tuple{u"tasks"_s, u"Zadania"_s, u"list-todo"_s},
          std::tuple{u"calendar"_s, u"Kalendarz"_s, u"calendar"_s}})
        out.append(item(id, title, icon, id == current));
    return out;
}

// Colours far apart, so a pixel tells which part it is: the ground black, the capsule white, its
// edge red, hover green, pressed blue, the pill yellow, its name orange, a badge magenta.
QVariantMap testLook(const QVariantList &items, const QVariantMap &theme = {})
{
    return {{u"background"_s, QColor(u"#000000"_s)},
            {u"elevated"_s, QColor(u"#ffffff"_s)},
            {u"borderSubtle"_s, QColor(u"#ff0000"_s)},
            {u"hover"_s, QColor(u"#00ff00"_s)},
            {u"pressed"_s, QColor(u"#0000ff"_s)},
            {u"accentBg"_s, QColor(u"#ffff00"_s)},
            {u"accentText"_s, QColor(u"#ff8800"_s)},
            {u"badge"_s, QColor(u"#ff00ff"_s)},
            {u"items"_s, items},
            {u"theme"_s, theme}};
}

bool near(at::Pixel p, at::Color c, int tolerance = 24)
{
    const auto close = [tolerance](int a, float b) { return std::abs(a - int(b * 255 + 0.5f)) <= tolerance; };
    return close(p.r, c.r) && close(p.g, c.g) && close(p.b, c.b);
}
bool reddish(at::Pixel p)
{
    return p.r - p.g > 60 && p.r - p.b > 60;
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<BottomNavView> view;
    QStringList actions;
    float toldHeight = -1;

    explicit Harness(const QVariantMap &look, float width = 412) : tw(platform->newWindow({width, 120}, 1))
    {
        view = app.newEntity<BottomNavView>(nullptr);
        view.update(app, [this, &look](BottomNavView &v, at::Context<BottomNavView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            v.onContentHeight = [this](float height) { toldHeight = height; };
            v.setLook(BottomNavLook::fromMap(look), cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    void setLook(const QVariantMap &look)
    {
        view.update(app, [&look](BottomNavView &v, at::Context<BottomNavView> &cx) {
            v.setLook(BottomNavLook::fromMap(look), cx);
        });
        tw.settle();
    }
    const BottomNavView &nav() { return view.read(app); }
    at::Rect capsule() { return nav().partBounds(-1, BottomNavView::Part::Capsule).value_or(at::Rect{}); }
    at::Pixel pixel(at::Point p) { return tw.pixel(int(p.x), int(p.y)); }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int index) { return nav().partBounds(index, BottomNavView::Part::Item).value_or(at::Rect{}); }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name == name)
                return n;
        return nullptr;
    }
};

} // namespace

class TestAtramentBottomNav : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void capsuleAndItems();
    void currentPillWithItsName();
    void tapsAsk();
    void extensionsButtons();
    void accessibility();
    void lookFromItsMap();
    void capsuleRoundedWithItsEdge();
    void itemsShareTheRest();
    void staleItemsForgotten();
    void hoverAndPressTint();
    void badgeAtTheIconsCorner();
    void longNameElidedInItsPill();
    void uiFontFromTheTokens();
    void partsByName();
    void namedPillAsNavPill();
    void namedLookFromItsMap();
    void captureAtThePillsEnd();
    void captureLookFromItsMap();
};

// The capsule held off the screen's sides and the window's bottom by its margins, as tall as its
// height; the items in it, side by side, at least a touch target wide.
void TestAtramentBottomNav::capsuleAndItems()
{
    Harness h({{u"items"_s, fiveViews(u"tasks"_s)}, {u"bottomInset"_s, 24}});
    const BottomNavLook &look = h.nav().look();
    const at::Rect capsule = h.nav().partBounds(-1, BottomNavView::Part::Capsule).value_or(at::Rect{});
    QCOMPARE(capsule.left(), look.sideMargin);
    QCOMPARE(capsule.right(), 412 - look.sideMargin);
    QCOMPARE(capsule.top(), look.topMargin);
    QCOMPARE(capsule.height(), look.capsuleHeight);
    QCOMPARE(h.nav().preferredHeight(), look.topMargin + look.capsuleHeight + look.bottomMargin + 24);
    QCOMPARE(h.toldHeight, h.nav().preferredHeight()); // told the host as the look came
    for (int i = 0; i < 5; ++i) {
        QVERIFY2(h.part(i).width() >= look.minItemWidth, qPrintable(QString::number(h.part(i).width())));
        QVERIFY(h.part(i).height() >= look.minItemWidth - 2);
        if (i > 0)
            QVERIFY(h.part(i).left() >= h.part(i - 1).right());
    }
}

// The current view's item: an accent pill with its name beside the icon, wider than the others;
// the others share the rest evenly.
void TestAtramentBottomNav::currentPillWithItsName()
{
    Harness h({{u"items"_s, fiveViews(u"search"_s)}});
    const BottomNavLook &look = h.nav().look();
    QVERIFY(h.part(2).width() > h.part(0).width());
    QCOMPARE(h.part(0).width(), h.part(4).width());
    bool pill = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == look.accentBg)
            pill = std::abs(q->bounds.left() - h.part(2).left()) < 1
                   && std::abs(q->bounds.width() - h.part(2).width()) < 1;
    QVERIFY(pill);
    QVERIFY(h.node(at::Role::Tab, u"Szukaj"));
}

// A tap on a view's tab asks to open it (`current`: the Journal's again opens today).
void TestAtramentBottomNav::tapsAsk()
{
    Harness h({{u"items"_s, fiveViews(u"journals"_s)}});
    h.tw.simulateTap(h.part(3).center());
    QCOMPARE(h.actions.last(), u"open current=false id=tasks"_s);
    h.tw.simulateTap(h.part(0).center());
    QCOMPARE(h.actions.last(), u"open current=true id=journals"_s);
}

// An extension's button: its label and icon, a tap asks to run it with its extension's name.
void TestAtramentBottomNav::extensionsButtons()
{
    QVariantList items = fiveViews(u"tasks"_s);
    items.append(item(u"timer"_s, u"Minutnik"_s, u"timer"_s, false, {{u"extension"_s, u"pomodoro"_s}}));
    Harness h({{u"items"_s, items}});
    h.tw.simulateTap(h.part(5).center());
    QCOMPARE(h.actions.last(), u"activate extension=pomodoro id=timer"_s);
}

// A tab list named "Navigation", a tab each named by its title, the current one selected.
void TestAtramentBottomNav::accessibility()
{
    Harness h({{u"items"_s, fiveViews(u"calendar"_s)}, {u"label"_s, u"Nawigacja"_s}});
    QVERIFY(h.node(at::Role::TabList, u"Nawigacja"));
    const at::AccessibilityNode *calendar = h.node(at::Role::Tab, u"Kalendarz");
    const at::AccessibilityNode *tasks = h.node(at::Role::Tab, u"Zadania");
    QVERIFY(calendar && tasks);
    QVERIFY(calendar->states.selected);
    QVERIFY(!tasks->states.selected);
}

void TestAtramentBottomNav::lookFromItsMap()
{
    const BottomNavLook defaults;
    const BottomNavLook look = BottomNavLook::fromMap({{u"accentBg"_s, QColor(u"#aa0000"_s)},
                                                       {u"capsuleHeight"_s, 60},
                                                       {u"theme"_s, QVariantMap{{u"iconSize"_s, 20}}},
                                                       {u"bottomInset"_s, 16}});
    QCOMPARE(look.accentBg, at::rgb(0xaa0000));
    QCOMPARE(look.elevated, defaults.elevated);
    QCOMPARE(look.capsuleHeight, 60.0f);
    QCOMPARE(look.sideMargin, defaults.sideMargin);
    QCOMPARE(look.tokens.iconSize, 20.0f);
    QCOMPARE(look.bottomInset, 16.0f);
    QVERIFY(look.items.empty());
}

// The capsule rounded at half its height, its edge a hairline over it (ShellBottomNav's border).
void TestAtramentBottomNav::capsuleRoundedWithItsEdge()
{
    Harness h(testLook(fiveViews(u"journals"_s)));
    const at::Rect c = h.capsule();
    QVERIFY(reddish(h.pixel({c.center().x, c.top()})));
    QVERIFY(reddish(h.pixel({c.left() + 8, c.top() + 8})));                 // on the arc of radius height / 2
    QVERIFY(near(h.pixel({c.left() + 6, c.top() + 6}), at::rgb(0x000000))); // outside it
    QVERIFY(near(h.pixel({c.center().x, c.top() + 3}), at::rgb(0xffffff)));
}

// The other items share what the current pill leaves, each wider than a touch target when room is.
void TestAtramentBottomNav::itemsShareTheRest()
{
    Harness h(testLook(fiveViews(u"tasks"_s)));
    const BottomNavLook look;
    float widths = 0;
    for (int i = 0; i < 5; ++i)
        widths += h.part(i).width();
    QVERIFY(std::abs(widths + 4 * look.itemGap + 2 * look.innerPadding - h.capsule().width()) < 0.5f);
    QVERIFY(h.part(0).width() > look.minItemWidth + 4);
}

// Fewer items: the parts of those gone go too.
void TestAtramentBottomNav::staleItemsForgotten()
{
    Harness h(testLook(fiveViews(u"tasks"_s)));
    QVERIFY(h.nav().partBounds(4, BottomNavView::Part::Item));
    h.setLook(testLook(fiveViews(u"tasks"_s).mid(0, 3)));
    QVERIFY(!h.nav().partBounds(4, BottomNavView::Part::Item));
    QVERIFY(h.nav().partBounds(2, BottomNavView::Part::Item));
}

// An item under the pointer tinted (hover), pressed darker; the current one keeps its pill.
void TestAtramentBottomNav::hoverAndPressTint()
{
    Harness h(testLook(fiveViews(u"calendar"_s)));
    for (int i : {0, 1}) {
        const at::Point p{h.part(i).left() + 6, h.part(i).center().y}; // its ground, off the icon
        h.tw.simulateMouseMove(p);
        QVERIFY2(near(h.pixel(p), at::rgb(0x00ff00)), qPrintable(QString::number(i)));
        h.tw.simulateMouseDown(p);
        QVERIFY(near(h.pixel(p), at::rgb(0x0000ff)));
        h.tw.simulateMouseUp(p);
    }
    const at::Point q{h.part(4).left() + 6, h.part(4).center().y};
    h.tw.simulateMouseMove(q);
    QVERIFY(near(h.pixel(q), at::rgb(0xffff00)));
}

// A count at the icon's corner (BBadge's accent pill): its height, a round one for a digit, wider
// for "99+", taller on touch; none for no count.
void TestAtramentBottomNav::badgeAtTheIconsCorner()
{
    QVariantList items = fiveViews(u"journals"_s);
    items[1] = item(u"allPages"_s, u"Strony"_s, u"files"_s, false, {{u"badge"_s, 120}});
    items[3] = item(u"flashcards"_s, u"Fiszki"_s, u"layers"_s, false, {{u"badge"_s, 1}});
    items[2] = item(u"search"_s, u"Szukaj"_s, u"search"_s, false, {{u"badge"_s, 99}});
    Harness h(testLook(items));
    const BottomNavLook look;
    const float iconSize = look.tokens.iconSize;
    const at::Rect item = h.part(3);
    const at::Rect badge = h.nav().partBounds(3, BottomNavView::Part::Badge).value_or(at::Rect{});
    QCOMPARE(badge.left(), item.center().x - iconSize / 2 + iconSize - look.badgeOffset);
    QCOMPARE(badge.top(), item.center().y - iconSize / 2 - look.badgeOffset);
    QCOMPARE(badge.height(), look.badgeHeight);
    QVERIFY(badge.width() >= look.badgeHeight && badge.width() < look.badgeHeight + 4); // a digit and the sides
    QVERIFY(near(h.pixel({badge.left() + 3, badge.center().y}), at::rgb(0xff00ff)));
    const float wide = h.nav().partBounds(1, BottomNavView::Part::Badge).value_or(at::Rect{}).width(); // "99+"
    const float ninetyNine = h.nav().partBounds(2, BottomNavView::Part::Badge).value_or(at::Rect{}).width();
    QVERIFY(wide > look.badgeHeight + 8);
    QVERIFY(ninetyNine > look.badgeHeight && ninetyNine < wide - 3); // 99 itself, no "+"
    QVERIFY(!h.nav().partBounds(0, BottomNavView::Part::Badge));
    QVERIFY(!h.nav().partBounds(4, BottomNavView::Part::Badge));

    Harness touch(testLook(items, {{u"touch"_s, true}}));
    QCOMPARE(touch.nav().partBounds(3, BottomNavView::Part::Badge).value_or(at::Rect{}).height(),
             look.badgeTouchHeight);
}

// A name too long for the bar: the pill takes what the others leave at their smallest, the name
// elided inside it — nothing of it drawn over the next item.
void TestAtramentBottomNav::longNameElidedInItsPill()
{
    QVariantList items = fiveViews(u"journals"_s);
    items[3] = item(u"tasks"_s, u"Zadania na dziś, jutro i pojutrze w Łodzi"_s, u"list-todo"_s, true);
    items[0] = item(u"journals"_s, u"Dziennik"_s, u"book-open"_s, false);
    Harness h(testLook(items));
    const BottomNavLook look;
    QVERIFY(h.part(3).width()
            <= h.capsule().width() - 2 * look.innerPadding - 4 * (look.minItemWidth + look.itemGap) + 0.5f);
    for (int i : {0, 1, 2, 4})
        QVERIFY(h.part(i).width() >= look.minItemWidth - 0.01f);
    const at::Rect next = h.part(4);
    for (float x = next.left() + 1; x < next.left() + 9; ++x)
        for (float y = next.center().y - 6; y <= next.center().y + 6; ++y)
            QVERIFY2(near(h.pixel({x, y}), at::rgb(0xffffff)),
                     qPrintable(QStringLiteral("%1,%2: %3 %4 %5; pill %6–%7, next %8–%9")
                                                       .arg(x)
                                                       .arg(y)
                                                       .arg(h.pixel({x, y}).r)
                                                       .arg(h.pixel({x, y}).g)
                                                       .arg(h.pixel({x, y}).b)
                                                       .arg(h.part(3).left())
                                                       .arg(h.part(3).right())
                                                       .arg(next.left())
                                                       .arg(next.right())));
}

// The bar's text in the theme's UI font (Theme.fontUi): another face, another width of the pill.
void TestAtramentBottomNav::uiFontFromTheTokens()
{
    Harness plain(testLook(fiveViews(u"journals"_s)));
    Harness mono(testLook(fiveViews(u"journals"_s), {{u"fontUi"_s, u"Brulion JetBrains Mono"_s}}));
    QVERIFY(mono.part(0).width() > plain.part(0).width() + 2);
}

// The parts' names the host's viewPartRect gives (the self-test's "capsule", "item", "badge").
void TestAtramentBottomNav::partsByName()
{
    QCOMPARE(BottomNavView::partNamed(u"capsule"_s), BottomNavView::Part::Capsule);
    QCOMPARE(BottomNavView::partNamed(u"badge"_s), BottomNavView::Part::Badge);
    QCOMPARE(BottomNavView::partNamed(u"item"_s), BottomNavView::Part::Item);
    QCOMPARE(BottomNavView::partNamed(u"name"_s), BottomNavView::Part::Name);
    QCOMPARE(BottomNavView::partNamed(u"anything"_s), BottomNavView::Part::Item);
}

// The new look's nav pill (DESIGN.md "Nav pill"): every item its icon over its name, the items
// sharing the capsule evenly, the current one a capsule of its own colour (Layer 4) with its icon
// and name in its text colour (ink) — not the accent pill; the others' names in the muted colour.
void TestAtramentBottomNav::namedPillAsNavPill()
{
    QVariantMap look = testLook(fiveViews(u"tasks"_s));
    look.insert(u"named"_s, true);
    look.insert(u"nameSize"_s, 11);
    look.insert(u"capsuleHeight"_s, 60);
    look.insert(u"current"_s, QColor(u"#00ffff"_s));
    look.insert(u"currentText"_s, QColor(u"#8800ff"_s));
    Harness h(look);
    for (int i = 0; i < 5; ++i) {
        const at::Rect name = h.nav().partBounds(i, BottomNavView::Part::Name).value_or(at::Rect{});
        QVERIFY2(name.height() > 0, qPrintable(QString::number(i)));
        QVERIFY2(name.top() > h.part(i).top() + 8, qPrintable(QString::number(name.top()))); // (under the icon)
        QVERIFY(name.bottom() <= h.part(i).bottom());
    }
    // The icon and its name 2 px apart, the two centred in the item.
    const at::Rect name0 = h.nav().partBounds(0, BottomNavView::Part::Name).value_or(at::Rect{});
    const float iconSize = BottomNavLook().tokens.iconSize;
    QCOMPARE(name0.top(), h.part(0).top() + (h.part(0).height() - (iconSize + 2 + name0.height())) / 2 + iconSize + 2);
    // Shared evenly: the current one as wide as the others.
    QCOMPARE(h.part(3).width(), h.part(0).width());
    QVERIFY(h.part(0).width() >= 48);
    QCOMPARE(h.capsule().height(), 60.0f);
    // The current one's ground, not the accent's.
    const at::Rect current = h.part(3);
    QVERIFY(near(h.tw.pixel(int(current.left() + 3), int(current.center().y)), at::rgb(0x00ffff)));
    int currentGlyphs = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == at::rgb(0x8800ff))
            ++currentGlyphs;
    QVERIFY(currentGlyphs >= 7); // ("Zadania")
}

void TestAtramentBottomNav::namedLookFromItsMap()
{
    const BottomNavLook look = BottomNavLook::fromMap({{u"named"_s, true},
                                                       {u"nameSize"_s, 11},
                                                       {u"current"_s, QColor(u"#26262b"_s)},
                                                       {u"currentText"_s, QColor(u"#ffffff"_s)}});
    QVERIFY(look.named);
    QCOMPARE(look.nameSize, 11.0f);
    QVERIFY(look.current == at::rgb(0x26262b));
    QVERIFY(look.currentText == at::rgb(0xffffff));
    QVERIFY(!BottomNavLook::fromMap({}).named);
}

// The new look's capture button (DESIGN.md "capture-button"): an item with `capture` set is drawn
// apart from the tabs — a circle of the look's `captureSize` in `capture`, `captureGap` after the
// capsule (narrower by them), at the bar's end and centred on the capsule — a button for screen
// readers, not a tab; a tap asks `capture` with nothing more.
void TestAtramentBottomNav::captureAtThePillsEnd()
{
    QVariantList items = fiveViews(u"tasks"_s).mid(0, 4);
    items.append(item(u"capture"_s, u"Szybka notatka"_s, u"plus"_s, false, {{u"capture"_s, true}}));
    QVariantMap look = testLook(items);
    look.insert(u"named"_s, true);
    look.insert(u"capsuleHeight"_s, 60);
    look.insert(u"sideMargin"_s, 12);
    look.insert(u"captureSize"_s, 56);
    look.insert(u"captureGap"_s, 8);
    look.insert(u"capture"_s, QColor(u"#884400"_s));
    look.insert(u"onCapture"_s, QColor(u"#00ff88"_s));
    Harness h(look);
    const at::Rect capsule = h.capsule();
    const at::Rect capture = h.part(4);
    QCOMPARE(capture.width(), 56.0f);
    QCOMPARE(capture.height(), 56.0f);
    QCOMPARE(capture.left(), capsule.right() + 8);
    QCOMPARE(capture.right(), 412.0f - 12);
    QCOMPARE(capture.center().y, capsule.center().y);
    QCOMPARE(capsule.left(), 12.0f);
    QVERIFY(h.part(3).right() <= capsule.right()); // (the four tabs in the capsule)
    // A circle of its colour (its corner the ground), its icon in its own.
    QVERIFY(near(h.pixel({capture.left() + 8, capture.center().y}), at::rgb(0x884400)));
    QVERIFY(near(h.pixel({capture.left() + 2, capture.top() + 2}), at::rgb(0x000000)));
    int iconPaths = 0; // ("+": its stroke's path, in the circle)
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && path->color == at::rgb(0x00ff88)
                                                                   && path->bounds.left() > capture.left()
                                                                   && path->bounds.right() < capture.right())
            ++iconPaths;
    QVERIFY(iconPaths >= 1);
    QVERIFY(h.node(at::Role::Button, u"Szybka notatka"));
    QVERIFY(!h.node(at::Role::Tab, u"Szybka notatka"));
    h.tw.simulateTap(capture.center());
    QCOMPARE(h.actions.last(), u"capture"_s);
    h.tw.simulateTap(h.part(0).center());
    QCOMPARE(h.actions.last(), u"open current=false id=journals"_s);
}

void TestAtramentBottomNav::captureLookFromItsMap()
{
    const BottomNavLook look = BottomNavLook::fromMap(
            {{u"captureSize"_s, 52},
             {u"captureGap"_s, 6},
             {u"capture"_s, QColor(u"#ff7a66"_s)},
             {u"onCapture"_s, QColor(u"#1a0703"_s)},
             {u"items"_s, QVariantList{item(u"capture"_s, u"+"_s, u"plus"_s, false, {{u"capture"_s, true}})}}});
    QCOMPARE(look.captureSize, 52.0f);
    QCOMPARE(look.captureGap, 6.0f);
    QVERIFY(look.capture == at::rgb(0xff7a66));
    QVERIFY(look.onCapture == at::rgb(0x1a0703));
    QCOMPARE(look.items.size(), std::size_t(1));
    QVERIFY(look.items.front().capture);
    QVERIFY(!BottomNavItem::fromMap({}).capture);
}

QTEST_GUILESS_MAIN(TestAtramentBottomNav)
#include "tst_atrament_bottomnav.moc"
