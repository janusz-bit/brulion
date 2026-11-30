// The toasts drawn by Atrament (src/app/views/atrament/toasts.h; docs/ATRAMENT.md "The views in
// Atrament (M3)", step 12, the shell's slice 3): BToast's pills stacked up from the bottom (one at
// the top with `atTop`), the kind's icon in its colour, the message wrapping to four lines, the
// action and close buttons asking, the hover told, the stack's height told; for screen readers a
// group per toast and its buttons.
#include "pageicons.h"
#include "scene/vectoricon.h"
#include "text/fonts.h"
#include "textmeasure.h"
#include "toasts.h"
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

QVariantMap toast(int id, const QString &text, const QString &kind = {}, const QString &action = {})
{
    return {{u"id"_s, id}, {u"text"_s, text}, {u"kind"_s, kind}, {u"actionText"_s, action}};
}

// Newest first, as the host's model holds them.
QVariantList two()
{
    return {toast(2, u"Przeniesiono do kosza „Zakupy”"_s, u"info"_s, u"Cofnij"_s),
            toast(1, u"Zsynchronizowano 12 plików"_s, u"success"_s)};
}

struct Harness {
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<ToastsView> view;
    QStringList actions;
    float told = 0;

    explicit Harness(const QVariantMap &look, at::Size size = {600, 300}) : tw(platform->newWindow(size, 1))
    {
        view = app.newEntity<ToastsView>(nullptr);
        view.update(app, [this, &look](ToastsView &v, at::Context<ToastsView> &cx) {
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QString line = action + u' ' + args.value(u"id"_s).toString();
                if (args.contains(u"on"_s))
                    line += args.value(u"on"_s).toBool() ? u" on"_s : u" off"_s;
                actions.append(line);
            };
            v.onContentHeight = [this](float height) { told = height; };
            v.setLook(ToastsLook::fromMap(look), cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int index, ToastsView::Part p = ToastsView::Part::Toast)
    {
        return view.read(app).partBounds(index, p).value_or(at::Rect{});
    }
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

class TestAtramentToasts : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void stackedUpFromTheBottom();
    void oneAtTheTop();
    void pillsAsBToast();
    void longWordsWrapToFourLines();
    void buttonsAsk();
    void pressOnAPillGoesThrough();
    void hoverTold();
    void accessibility();
    void kindsIconsAndColours();
    void heightToldOnceChanged();
    void partsOfToastsGone();
    void pillAsWideAsItsParts();
    void lookFromItsMap();
};

// Newest at the bottom, the older above it, a gap between; the stack's height told.
void TestAtramentToasts::stackedUpFromTheBottom()
{
    Harness h({{u"toasts"_s, two()}});
    const ToastsLook look;
    QVERIFY(h.part(0).top() > h.part(1).bottom());
    QCOMPARE(h.part(0).top() - h.part(1).bottom(), look.gap);
    QCOMPARE(h.told, h.part(0).bottom());
    QCOMPARE(h.part(1).top(), 0.0f);
}

// At the top: the newest first.
void TestAtramentToasts::oneAtTheTop()
{
    Harness h({{u"toasts"_s, two()}, {u"atTop"_s, true}});
    QCOMPARE(h.part(0).top(), 0.0f);
    QVERIFY(h.part(1).top() > h.part(0).bottom());
}

// BToast's pill: at most 480 wide and centred (compact: the view's width), at least 44 tall (46 with
// its close button, as BToast), on the
// inverse surface, the kind's icon in its colour.
void TestAtramentToasts::pillsAsBToast()
{
    Harness h({{u"toasts"_s, QVariantList{toast(1, QString(80, u'ż'), u"error"_s)}},
               {u"surface"_s, QColor(u"#202020"_s)},
               {u"error"_s, QColor(u"#ff0000"_s)}},
              {800, 300});
    const at::Rect pill = h.part(0);
    QCOMPARE(pill.width(), 480.0f);
    QCOMPARE(pill.center().x, 400.0f);
    QVERIFY(pill.height() >= 44);
    QVERIFY(near(h.tw.pixel(int(pill.left() + 6), int(pill.center().y)), at::rgb(0x202020)));
    int red = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && path->color == at::rgb(0xff0000))
            ++red;
    QVERIFY(red > 0);
    Harness compact({{u"toasts"_s, QVariantList{toast(1, u"Krótko"_s)}}, {u"compact"_s, true}}, {400, 200});
    QCOMPARE(compact.part(0).width(), 400.0f);
    Harness small({{u"toasts"_s, QVariantList{toast(1, u"Krótko"_s)}}}, {800, 200});
    QVERIFY(small.part(0).width() < 300); // (as wide as its words, up to 480)
    // (BToast's: the close button's 32 and the padding, over its least 44.)
    const ToastsLook look;
    QCOMPARE(small.part(0).height(), std::max(look.minHeight, look.buttonHeight + 2 * look.paddingY));
}

// A long message wraps — no more than four lines.
void TestAtramentToasts::longWordsWrapToFourLines()
{
    const ToastsLook look;
    Harness two({{u"toasts"_s, QVariantList{toast(1, (u"słowo "_s).repeated(20))}}});
    QVERIFY2(two.part(0).height() > look.minHeight, qPrintable(QString::number(two.part(0).height())));
    Harness many({{u"toasts"_s, QVariantList{toast(1, (u"słowo "_s).repeated(200))}}});
    QVERIFY2(many.part(0).height() <= 4 * look.lineHeight + 2 * look.paddingY + 0.5f,
             qPrintable(QString::number(many.part(0).height())));
}

// The action's and the close button's clicks ask; a click on the words asks nothing.
void TestAtramentToasts::buttonsAsk()
{
    Harness h({{u"toasts"_s, two()}});
    QVERIFY(h.part(0, ToastsView::Part::Action).width() > 0);
    QVERIFY(!h.view.read(h.app).partBounds(1, ToastsView::Part::Action)); // (no action)
    h.tw.simulateClick(h.part(0, ToastsView::Part::Action).center());
    h.tw.simulateClick(h.part(1, ToastsView::Part::Close).center());
    h.tw.simulateClick({h.part(1).left() + 40, h.part(1).center().y});
    QStringList asked;
    for (const QString &a : h.actions)
        if (!a.startsWith(u"hover"))
            asked.append(a);
    QCOMPARE(asked, (QStringList{u"action 2"_s, u"close 1"_s}));
}

// BToast is a Control, and a Control takes no press (checked with qmltestrunner: a MouseArea under
// a T.Control gets the mouse's and the finger's): a press on a pill's words or beside the pills is
// not the stack's — the host lets it go on to the list under the stack; one on its buttons is.
void TestAtramentToasts::pressOnAPillGoesThrough()
{
    Harness h({{u"toasts"_s, two()}}, {800, 300});
    const at::Rect pill = h.part(1);
    QVERIFY(pill.left() > 20);
    QVERIFY(!h.tw.simulateMouseDown({pill.left() + 40, pill.center().y}));
    QVERIFY(!h.tw.simulateMouseDown({10, pill.center().y}));
    QVERIFY(h.tw.simulateMouseDown(h.part(1, ToastsView::Part::Close).center()));
}

// The pointer over a toast and gone: told (the host pauses that toast's timer).
void TestAtramentToasts::hoverTold()
{
    Harness h({{u"toasts"_s, two()}}, {600, 300});
    h.tw.simulateMouseMove(h.part(1).center());
    QCOMPARE(h.actions, (QStringList{u"hover 1 on"_s}));
    h.tw.simulateMouseMove(h.part(0).center());
    QCOMPARE(h.actions, (QStringList{u"hover 1 on"_s, u"hover 1 off"_s, u"hover 2 on"_s}));
}

// A group per toast named by its words, the action and the close buttons.
void TestAtramentToasts::accessibility()
{
    Harness h({{u"toasts"_s, two()}, {u"dismiss"_s, u"Zamknij"_s}});
    QVERIFY(h.node(at::Role::Group, u"Zsynchronizowano 12 plików"));
    QVERIFY(h.node(at::Role::Button, u"Cofnij"));
    int closes = 0;
    for (const at::AccessibilityNode *n : h.window().accessibilityTree().nodes())
        closes += n->role == at::Role::Button && n->name == u"Zamknij";
    QCOMPARE(closes, 2);
}

void TestAtramentToasts::lookFromItsMap()
{
    const ToastsLook defaults;
    const ToastsLook look =
            ToastsLook::fromMap({{u"surface"_s, QColor(u"#101010"_s)}, {u"minHeight"_s, 52}, {u"atTop"_s, true}});
    QCOMPARE(look.surface, at::rgb(0x101010));
    QCOMPARE(look.minHeight, 52.0f);
    QCOMPARE(look.gap, defaults.gap);
    QVERIFY(look.atTop && !look.compact);
    const ToastItem i = ToastItem::fromMap(toast(7, u"x"_s, u"warning"_s, u"Cofnij"_s));
    QCOMPARE(i.id, u"7"_s);
    QVERIFY(i.kind == u"warning" && i.actionText == u"Cofnij");
    QCOMPARE(ToastsView::partNamed(u"action"_s), ToastsView::Part::Action);
    QCOMPARE(ToastsView::partNamed(u"close"_s), ToastsView::Part::Close);
    QCOMPARE(ToastsView::partNamed(u"toast"_s), ToastsView::Part::Toast);
}

// Each kind its icon (BToast's: info, circle-check, triangle-alert, circle-alert) in its colour; an
// unknown kind is info's.
void TestAtramentToasts::kindsIconsAndColours()
{
    const struct {
        const char16_t *kind;
        const char16_t *icon;
        unsigned colour;
    } kinds[] = {{u"info", u"info", 0x0000ff},
                 {u"success", u"circle-check", 0x00ff00},
                 {u"warning", u"triangle-alert", 0xffff00},
                 {u"error", u"circle-alert", 0xff0000},
                 {u"inne", u"info", 0x0000ff}};
    for (const auto &k : kinds) {
        Harness h({{u"toasts"_s, QVariantList{toast(1, u"Słowa"_s, QString::fromUtf16(k.kind))}},
                   {u"info"_s, QColor(u"#0000ff"_s)},
                   {u"success"_s, QColor(u"#00ff00"_s)},
                   {u"warning"_s, QColor(u"#ffff00"_s)},
                   {u"error"_s, QColor(u"#ff0000"_s)}});
        const auto icon = editor::atr::pageIcon(QString::fromUtf16(k.icon));
        QVERIFY(icon);
        const std::size_t points = icon->outline(ToastsLook{}.tokens.iconSize)->stroke.points.size();
        int found = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<at::PathPrimitive>(&p); path && path->color == at::rgb(k.colour))
                found += path->points.size() == points;
        QVERIFY2(found == 1, qPrintable(QString::fromUtf16(k.kind)));
    }
}

// The stack's height told when it changed, not with every frame.
void TestAtramentToasts::heightToldOnceChanged()
{
    int tells = 0;
    Harness h({{u"toasts"_s, two()}});
    h.view.update(h.app, [&tells](ToastsView &v, at::Context<ToastsView> &) {
        v.onContentHeight = [&tells](float) { ++tells; };
    });
    h.window().refresh();
    h.tw.settle();
    QCOMPARE(tells, 0);
    h.view.update(h.app, [](ToastsView &v, at::Context<ToastsView> &cx) {
        v.setLook(ToastsLook::fromMap({{u"toasts"_s, QVariantList{toast(1, u"Jedna"_s)}}}), cx);
    });
    h.tw.settle();
    QCOMPARE(tells, 1);
}

// A toast gone: its parts with it.
void TestAtramentToasts::partsOfToastsGone()
{
    Harness h({{u"toasts"_s, two()}});
    QVERIFY(h.view.read(h.app).partBounds(1, ToastsView::Part::Toast));
    h.view.update(h.app, [](ToastsView &v, at::Context<ToastsView> &cx) {
        v.setLook(ToastsLook::fromMap({{u"toasts"_s, QVariantList{toast(1, u"Jedna"_s)}}}), cx);
    });
    h.tw.settle();
    QVERIFY(!h.view.read(h.app).partBounds(1, ToastsView::Part::Toast));
}

// A short toast as wide as BToast's parts: the padding, the icon, the words, the close button —
// the action 2 px before it.
void TestAtramentToasts::pillAsWideAsItsParts()
{
    const ToastsLook look;
    Harness h({{u"toasts"_s, QVariantList{toast(1, u"Krótko"_s)}}}, {800, 200});
    const float words = textmeasure::advanceOf(h.app, *h.platform, u"Krótko", look.tokens.textBase, false);
    const float expected = look.paddingStart + look.tokens.iconSize + look.iconGap + words + look.trailingGap
                           + look.buttonHeight + look.paddingEnd;
    QVERIFY2(std::abs(h.part(0).width() - expected) < 0.5f,
             qPrintable(QString::number(h.part(0).width()) + u" / "_s + QString::number(expected)));
    Harness action({{u"toasts"_s, QVariantList{toast(2, u"Krótko"_s, u"info"_s, u"Cofnij"_s)}}}, {800, 200});
    QCOMPARE(action.part(0, ToastsView::Part::Close).left() - action.part(0, ToastsView::Part::Action).right(), 2.0f);
    // (The action: its words, semibold, and 10 px on each side.)
    const float undo =
            textmeasure::advanceOf(action.app, *action.platform, u"Cofnij", look.tokens.textControl, false, true);
    QVERIFY2(std::abs(action.part(0, ToastsView::Part::Action).width() - (undo + 20)) < 0.5f,
             qPrintable(QString::number(action.part(0, ToastsView::Part::Action).width()) + u" / "_s
                        + QString::number(undo)));
}

QTEST_GUILESS_MAIN(TestAtramentToasts)
#include "tst_atrament_toasts.moc"
