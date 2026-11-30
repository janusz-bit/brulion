// Atrament's controls (src/atrament/ui/controls.h; docs/ATRAMENT.md "The views in Atrament (M3)",
// step 8): a switch, a segmented choice and a slider in a view that keeps their values (one writer:
// their callbacks ask, the view changes) — each one's look at its values, its clicks and keys, the
// slider's press, drag, steps and ends, and what screen readers are told and can do.
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/controls.h"
#include "ui/testplatform.h"

#include <QtTest>

#include <memory>

using namespace brulion::atrament;
using namespace Qt::StringLiterals;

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

QString str(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// Colours a test tells apart.
ControlLook testLook()
{
    ControlLook look;
    look.trackOff = rgb(0x808080);
    look.trackOn = rgb(0x0000ff);
    look.knob = rgb(0xffffff);
    look.band = rgb(0xe0e0e0);
    look.raised = rgb(0xffff00);
    look.rail = rgb(0xc0c0c0);
    look.fill = rgb(0xff0000);
    look.muted = rgb(0x00a000);
    return look;
}

const std::u16string kOptions[] = {u"Jasny", u"Ciemny", u"Systemowy"};

struct View {
    bool on = false;
    bool motion = false;
    int choice = 0;
    float value = 40;
    std::u16string valueText; // the slider's words for its value (empty: its number)
    int toggles = 0, picks = 0, changes = 0;
    FocusHandle switchFocus, choiceFocus, sliderFocus;
    AnyElement render(Window &, Context<View> &cx)
    {
        if (!switchFocus) {
            switchFocus = cx.newFocusHandle();
            choiceFocus = cx.newFocusHandle();
            sliderFocus = cx.newFocusHandle();
        }
        const ControlLook look = testLook();
        return div()
                .sizeFull()
                .flexCol()
                .gap(20)
                .p(20)
                .bg(white())
                .child(switchControl(u"wifi", on, u"Synchronizacja w tle",
                                     cx.listener([](View &v, bool to, Window &, Context<View> &c) {
                                         v.on = to;
                                         ++v.toggles;
                                         c.notify();
                                     }),
                                     look)
                               .trackFocus(switchFocus))
                .child(segmented(u"theme", kOptions, choice, u"Motyw",
                                 cx.listener([](View &v, int to, Window &, Context<View> &c) {
                                     v.choice = to;
                                     ++v.picks;
                                     c.notify();
                                 }),
                                 look)
                               .trackFocus(choiceFocus))
                .child(slider(u"size", value, 0, 100, 5, u"Rozmiar tekstu",
                              cx.listener([](View &v, float to, Window &, Context<View> &c) {
                                  v.value = to;
                                  ++v.changes;
                                  c.notify();
                              }),
                              look, valueText)
                               .trackFocus(sliderFocus))
                .child(switchControl(u"motion", motion, u"Ogranicz ruch", u"Wyłącz animacje.",
                                     cx.listener([](View &v, bool to, Window &, Context<View> &c) {
                                         v.motion = to;
                                         c.notify();
                                     }),
                                     look));
    }
};

struct Harness {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw;
    Entity<View> view;
    Harness() : tw(platform->newWindow({400, 300}, 1))
    {
        view = app.newEntity<View>();
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    Window &window() { return *app.windows().front(); }
    const View &state() { return view.read(app); }
    const AccessibilityNode *node(Role role, std::u16string_view name = {})
    {
        for (const AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
    QString dump() { return str(window().accessibilityTree().dump()); }
    bool near(Color c, Point p, int d = 12)
    {
        const Pixel px = tw.pixel(int(p.x), int(p.y));
        return std::abs(int(c.r * 255) - px.r) <= d && std::abs(int(c.g * 255) - px.g) <= d
               && std::abs(int(c.b * 255) - px.b) <= d;
    }
    // A pixel of `c` inside `r`.
    bool anyIn(Color c, Rect r)
    {
        for (int y = int(r.top()); y < int(r.bottom()); ++y)
            for (int x = int(r.left()); x < int(r.right()); ++x)
                if (near(c, {float(x) + 0.5f, float(y) + 0.5f}, 20))
                    return true;
        return false;
    }
};

// BSpinner (paintSpinner) on the platform's clock, 30 px across in the middle of 40 × 40.
struct Spinning {
    AnyElement render(Window &, Context<Spinning> &)
    {
        return div().sizeFull().bg(white()).child(canvas([](Rect b, Window &w, App &a) {
                                                      paintSpinner(w, b.center(), 30, rgb(0x0000ff),
                                                                   a.platform().now());
                                                  }).sizeFull());
    }
};

// The window's pixels as they are now.
QByteArray snapshot(const TestWindow &tw)
{
    QByteArray bytes;
    for (int y = 0; y < tw.image().height; ++y)
        for (int x = 0; x < tw.image().width; ++x) {
            const Pixel p = tw.pixel(x, y);
            bytes.append(char(p.r)).append(char(p.g)).append(char(p.b)).append(char(p.a));
        }
    return bytes;
}

} // namespace

class TestAtramentControls : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void switchToggles();
    void switchShowsItsStateBeyondColour();
    void switchWithADescription();
    void segmentedPicks();
    void segmentIcons();
    void checkBoxToggles();
    void sliderPressDragAndKeys();
    void sliderForScreenReaders();
    void sliderValues_data();
    void sliderValues();
    void sliderValueTexts_data();
    void sliderValueTexts();
    void segmentKeys_data();
    void segmentKeys();
    void sliderKeys_data();
    void sliderKeys();
    void sliderShares();
    void spinnerStandsStillWithReducedMotion();
};

void TestAtramentControls::switchToggles()
{
    Harness h;
    const ControlLook look = testLook();
    const AccessibilityNode *sw = h.node(Role::Switch, u"Synchronizacja");
    QVERIFY2(sw, qPrintable(h.dump()));
    QVERIFY(sw->states.checkable && !sw->states.checked);
    QVERIFY(sw->actions & actionBit(AccessibilityAction::Click));
    // Off: the track grey at the right end of the row.
    const Rect row = sw->bounds;
    QVERIFY(h.anyIn(look.trackOff, Rect::fromLTRB(row.right() - 40, row.top(), row.right(), row.bottom())));
    QVERIFY(!h.anyIn(look.trackOn, row));
    // A click: on (asked, then given by the view), the track blue.
    h.tw.simulateClick(row.center());
    QCOMPARE(h.state().toggles, 1);
    QVERIFY(h.state().on);
    sw = h.node(Role::Switch, u"Synchronizacja");
    QVERIFY(sw->states.checked);
    QVERIFY(h.anyIn(look.trackOn, sw->bounds));
    // With the keyboard (focused by the click): Space, then Enter.
    h.tw.simulateKeystrokes(u"space");
    QVERIFY(!h.state().on);
    h.tw.simulateKeystrokes(u"enter");
    QVERIFY(h.state().on);
    QCOMPARE(h.state().toggles, 3);
    // Other keys: nothing, and on to what is around it.
    QVERIFY(!h.tw.simulateKeystrokes(u"a"));
    QCOMPARE(h.state().toggles, 3);
    // A screen reader's Click toggles too.
    QVERIFY(h.window().performAccessibilityAction(h.node(Role::Switch)->id, AccessibilityAction::Click));
    h.tw.settle();
    QVERIFY(!h.state().on);
}

void TestAtramentControls::switchShowsItsStateBeyondColour()
{
    // The knob at the track's end of the state, a mark in it (check / cross: paths in the track's
    // colour inside the knob) — of the first switch (the one with a description has its own).
    Harness h;
    const ControlLook look = testLook();
    const Rect off = h.node(Role::Switch, u"Synchronizacja")->bounds;
    auto marks = [&h, off](Color colour) {
        std::vector<Rect> out;
        for (const Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *path = std::get_if<PathPrimitive>(&p);
                path && path->color == colour && off.contains(path->bounds.center()))
                out.push_back(path->bounds);
        return out;
    };
    auto knobMarks = [&marks](Color colour) { return int(marks(colour).size()); };
    QVERIFY(knobMarks(look.trackOff) > 0);
    // The marks inside the knob: a cross (as wide as tall) off, a check (wider than tall) on.
    auto markBounds = [&marks](Color colour) {
        std::optional<Rect> out;
        for (const Rect &b : marks(colour))
            out = out ? out->united(b) : b;
        return out.value_or(Rect{});
    };
    const Rect knobOff =
            Rect::fromLTRB(off.right() - 34 + 2, off.center().y - 8, off.right() - 34 + 18, off.center().y + 8);
    const Rect cross = markBounds(look.trackOff);
    QVERIFY2(knobOff.contains(cross.origin) && knobOff.contains({cross.right(), cross.bottom()}),
             qPrintable(u"%1,%2 %3x%4"_s.arg(cross.left()).arg(cross.top()).arg(cross.width()).arg(cross.height())));
    QVERIFY(std::abs(cross.width() - cross.height()) < 1);
    // (The knob's edge beside its mark: x 4.5 of the track off, 29.5 on.)
    QVERIFY(h.near(look.knob, {off.right() - 34 + 4.5f, off.center().y}));
    QVERIFY(!h.near(look.knob, {off.right() - 4.5f, off.center().y}));
    h.tw.simulateClick(off.center());
    QVERIFY(knobMarks(look.trackOn) > 0);
    const Rect check = markBounds(look.trackOn);
    const Rect knobOn = Rect::fromLTRB(off.right() - 18, off.center().y - 8, off.right() - 2, off.center().y + 8);
    QVERIFY(knobOn.contains(check.origin) && knobOn.contains({check.right(), check.bottom()}));
    QVERIFY(check.width() > check.height() + 1);
    QVERIFY(h.near(look.knob, {off.right() - 4.5f, off.center().y}));
    QVERIFY(!h.near(look.knob, {off.right() - 34 + 4.5f, off.center().y}));
}

// A switch with a description (a settings row's): the description muted below the label, told to
// screen readers; the track centred on both lines; a click on the description toggles it too.
void TestAtramentControls::switchWithADescription()
{
    Harness h;
    const ControlLook look = testLook();
    const AccessibilityNode *plain = h.node(Role::Switch, u"Synchronizacja");
    const AccessibilityNode *sw = h.node(Role::Switch, u"Ogranicz ruch");
    QVERIFY2(sw, qPrintable(h.dump()));
    QCOMPARE(str(sw->name), u"Ogranicz ruch"_s);
    QCOMPARE(str(sw->description), u"Wyłącz animacje."_s);
    QVERIFY(plain->description.empty());
    const Rect row = sw->bounds;
    QVERIFY2(row.height() > plain->bounds.height() + 4,
             qPrintable(u"%1 %2"_s.arg(row.height()).arg(plain->bounds.height())));
    // The description in the muted colour, in the row's lower half; the label's half has none.
    const Rect text = Rect::fromLTRB(row.left(), row.top(), row.right() - 50, row.bottom());
    QVERIFY(h.anyIn(look.muted, Rect::fromLTRB(text.left(), text.center().y, text.right(), text.bottom())));
    QVERIFY(!h.anyIn(look.muted, Rect::fromLTRB(text.left(), text.top(), text.right(), text.top() + 8)));
    // The track on the row's middle.
    QVERIFY(h.anyIn(look.trackOff,
                    Rect::fromLTRB(row.right() - 34, row.center().y - 2, row.right(), row.center().y + 2)));
    h.tw.simulateClick({text.left() + 10, text.bottom() - 6});
    QVERIFY(h.state().motion);
}

// A segment's icon before its word (System / Light / Dark with theirs); a segment the icon function
// gives nothing for has none; a click on the icon picks its segment.
void TestAtramentControls::segmentIcons()
{
    struct Icons {
        int picked = -1;
        AnyElement render(Window &, Context<Icons> &cx)
        {
            const std::u16string options[] = {u"System", u"Jasny", u"Ciemny"};
            return div().w(400).h(100).p(20).bg(white()).child(segmented(
                    u"theme", options, 0, u"Motyw",
                    cx.listener([](Icons &v, int to, Window &, Context<Icons> &) { v.picked = to; }), testLook(),
                    [](int i) -> AnyElement {
                        return i == 2 ? AnyElement() : AnyElement(div().size(14).bg(rgb(i == 0 ? 0x00ff00 : 0xff00ff)));
                    }));
        }
    };
    auto platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({400, 100}, 1);
    Entity<Icons> view = app.newEntity<Icons>();
    app.openWindow(tw, view);
    app.windows().front()->setAccessibilityEnabled(true);
    tw.settle();
    auto tab = [&app](std::u16string_view name) -> Rect {
        for (const AccessibilityNode *n : app.windows().front()->accessibilityTree().nodes())
            if (n->role == Role::Tab && n->name == name)
                return n->bounds;
        return {};
    };
    auto iconIn = [&tw](Color c, Rect r) {
        for (const Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<Quad>(&p); q && q->background.color == c && r.contains(q->bounds.center()))
                return q->bounds;
        return Rect{};
    };
    const Rect system = tab(u"System"), light = tab(u"Jasny");
    const Rect systemIcon = iconIn(rgb(0x00ff00), system);
    QVERIFY(systemIcon.width() > 13);
    QVERIFY(iconIn(rgb(0xff00ff), light).width() > 13);
    QCOMPARE(iconIn(rgb(0x00ff00), tab(u"Ciemny")).width(), 0.0f);
    QCOMPARE(iconIn(rgb(0xff00ff), tab(u"Ciemny")).width(), 0.0f);
    // (Before the word: the icon in the segment's left half.)
    QVERIFY(systemIcon.center().x < system.center().x);
    tw.simulateClick(iconIn(rgb(0xff00ff), light).center());
    QCOMPARE(view.read(app).picked, 1);
}

// A check box: its label beside a 16-px box, filled with a check when checked; a click, Space and
// Enter ask for the other state; for screen readers a check box named by its label.
void TestAtramentControls::checkBoxToggles()
{
    struct Box {
        bool checked = false;
        int asked = 0;
        FocusHandle focus;
        AnyElement render(Window &, Context<Box> &cx)
        {
            if (!focus)
                focus = cx.newFocusHandle();
            return div().w(300).h(100).p(20).bg(white()).child(
                    checkBox(u"zadania", checked, u"Zadania",
                             cx.listener([](Box &b, bool on, Window &, Context<Box> &c) {
                                 b.checked = on;
                                 ++b.asked;
                                 c.notify();
                             }),
                             testLook())
                            .trackFocus(focus));
        }
    };
    auto platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({300, 100}, 1);
    Entity<Box> view = app.newEntity<Box>();
    app.openWindow(tw, view);
    app.windows().front()->setAccessibilityEnabled(true);
    tw.settle();
    auto node = [&app]() -> const AccessibilityNode * {
        for (const AccessibilityNode *n : app.windows().front()->accessibilityTree().nodes())
            if (n->role == Role::CheckBox && n->name == u"Zadania")
                return n;
        return nullptr;
    };
    auto filled = [&tw](Rect r) {
        for (const Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<Quad>(&p);
                q && q->background.color == testLook().trackOn && r.contains(q->bounds.center()))
                return true;
        return false;
    };
    // The box: framed in the off colour while unchecked, filled (no frame) with a check — wider than
    // tall, not the switch's cross — when checked.
    auto frame = [&tw](Rect r) {
        for (const Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<Quad>(&p);
                q && q->borderColor == testLook().trackOff && q->borderWidths.top > 0 && r.contains(q->bounds.center()))
                return true;
        return false;
    };
    auto mark = [&tw](Rect r) {
        std::optional<Rect> out;
        for (const Primitive &p : tw.lastScene()->primitives())
            if (const auto *path = std::get_if<PathPrimitive>(&p);
                path && path->color == testLook().knob && r.contains(path->bounds.center()))
                out = out ? out->united(path->bounds) : path->bounds;
        return out;
    };
    QVERIFY(node());
    QVERIFY(node()->states.checkable && !node()->states.checked);
    QVERIFY(!filled(node()->bounds));
    QVERIFY(frame(node()->bounds));
    QVERIFY(!mark(node()->bounds));
    tw.simulateClick(node()->bounds.center());
    QCOMPARE(view.read(app).asked, 1);
    QVERIFY(node()->states.checked);
    QVERIFY(filled(node()->bounds));
    QVERIFY(!frame(node()->bounds));
    const std::optional<Rect> check = mark(node()->bounds);
    QVERIFY(check && check->width() > check->height() + 1);
    tw.simulateKeystrokes(u"space");
    QVERIFY(!view.read(app).checked);
    tw.simulateKeystrokes(u"enter");
    QVERIFY(view.read(app).checked);
    QCOMPARE(view.read(app).asked, 3);
}

void TestAtramentControls::segmentedPicks()
{
    Harness h;
    const ControlLook look = testLook();
    const AccessibilityNode *list = h.node(Role::TabList, u"Motyw");
    QVERIFY2(list, qPrintable(h.dump()));
    const AccessibilityNode *dark = h.node(Role::Tab, u"Ciemny");
    QVERIFY(dark && !dark->states.selected);
    QVERIFY(h.node(Role::Tab, u"Jasny")->states.selected);
    // A click on "Ciemny": picked, raised.
    h.tw.simulateClick(dark->bounds.center());
    QCOMPARE(h.state().choice, 1);
    QVERIFY(h.node(Role::Tab, u"Ciemny")->states.selected);
    QVERIFY(h.near(look.raised,
                   {h.node(Role::Tab, u"Ciemny")->bounds.left() + 6, h.node(Role::Tab, u"Ciemny")->bounds.center().y}));
    QVERIFY(h.near(look.band,
                   {h.node(Role::Tab, u"Jasny")->bounds.left() + 6, h.node(Role::Tab, u"Jasny")->bounds.center().y}));
    // The keys: → the next, at the end it stays; ← back; Home, End.
    h.tw.simulateKeystrokes(u"right");
    QCOMPARE(h.state().choice, 2);
    const int picks = h.state().picks;
    h.tw.simulateKeystrokes(u"right");
    QCOMPARE(h.state().choice, 2);
    QCOMPARE(h.state().picks, picks); // (nothing asked)
    h.tw.simulateKeystrokes(u"home");
    QCOMPARE(h.state().choice, 0);
    h.tw.simulateKeystrokes(u"end");
    QCOMPARE(h.state().choice, 2);
    h.tw.simulateKeystrokes(u"left");
    QCOMPARE(h.state().choice, 1);
    // The keys stop there; others go on.
    QVERIFY(h.tw.simulateKeystrokes(u"right"));
    QVERIFY(!h.tw.simulateKeystrokes(u"a"));
    QCOMPARE(h.state().choice, 2);
    h.tw.simulateKeystrokes(u"left");
    // A click on the one picked asks nothing.
    const int before = h.state().picks;
    h.tw.simulateClick(h.node(Role::Tab, u"Ciemny")->bounds.center());
    QCOMPARE(h.state().picks, before);
}

void TestAtramentControls::sliderPressDragAndKeys()
{
    Harness h;
    const ControlLook look = testLook();
    const AccessibilityNode *s = h.node(Role::Slider, u"Rozmiar");
    QVERIFY2(s, qPrintable(h.dump()));
    const Rect track = s->bounds;
    // 40 of 0–100: the fill red up to 40 % of the track, the rail after it.
    QVERIFY(h.anyIn(look.fill,
                    Rect::fromLTRB(track.left(), track.top(), track.left() + track.width() * 0.3f, track.bottom())));
    QVERIFY(h.anyIn(look.rail, Rect::fromLTRB(track.left() + track.width() * 0.6f, track.top(), track.right() - 4,
                                              track.bottom())));
    QVERIFY(!h.anyIn(look.fill, Rect::fromLTRB(track.left() + track.width() * 0.6f, track.top(), track.right() - 4,
                                               track.bottom())));
    // A press at a quarter: 25; dragged to four fifths: 80 (steps of 5); past the end: 100.
    const float y = track.center().y;
    auto at = [&](float share) { return Point{track.left() + track.width() * share, y}; };
    h.tw.simulateMouseDown(at(0.26f));
    QCOMPARE(h.state().value, 25.0f);
    h.tw.simulateMouseMove(at(0.79f), MouseButton::Left);
    QCOMPARE(h.state().value, 80.0f);
    h.tw.simulateMouseMove({track.right() + 80, y + 40}, MouseButton::Left);
    QCOMPARE(h.state().value, 100.0f);
    h.tw.simulateMouseUp({track.right() + 80, y + 40});
    // After the release, a move changes nothing.
    h.tw.simulateMouseMove(at(0.5f));
    QCOMPARE(h.state().value, 100.0f);
    // A press and a release over it: then a move with the button held (pressed elsewhere) neither.
    h.tw.simulateMouseDown(at(0.6f));
    h.tw.simulateMouseUp(at(0.6f));
    QCOMPARE(h.state().value, 60.0f);
    h.tw.simulateMouseMove(at(0.9f), MouseButton::Left);
    QCOMPARE(h.state().value, 60.0f);
    h.tw.simulateMouseUp(at(0.9f));
    h.tw.simulateMouseDown(at(0.99f));
    h.tw.simulateMouseMove({track.right() + 80, y + 40}, MouseButton::Left);
    h.tw.simulateMouseUp({track.right() + 80, y + 40});
    QCOMPARE(h.state().value, 100.0f);
    // Other keys go on, nothing asked.
    QVERIFY(!h.tw.simulateKeystrokes(u"a"));
    // The keys (focused by the press): a step, ten steps, the ends.
    h.tw.simulateKeystrokes(u"left");
    QCOMPARE(h.state().value, 95.0f);
    h.tw.simulateKeystrokes(u"pagedown");
    QCOMPARE(h.state().value, 45.0f);
    h.tw.simulateKeystrokes(u"down");
    QCOMPARE(h.state().value, 40.0f);
    h.tw.simulateKeystrokes(u"up right");
    QCOMPARE(h.state().value, 50.0f);
    h.tw.simulateKeystrokes(u"pageup pageup");
    QCOMPARE(h.state().value, 100.0f);
    h.tw.simulateKeystrokes(u"home");
    QCOMPARE(h.state().value, 0.0f);
    const int changes = h.state().changes;
    h.tw.simulateKeystrokes(u"home"); // (already there: nothing asked)
    QCOMPARE(h.state().changes, changes);
    h.tw.simulateKeystrokes(u"end");
    QCOMPARE(h.state().value, 100.0f);
}

void TestAtramentControls::sliderForScreenReaders()
{
    Harness h;
    // A move over it before any press asks nothing.
    h.tw.simulateMouseMove(h.node(Role::Slider, u"Rozmiar")->bounds.center());
    QCOMPARE(h.state().changes, 0);
    const AccessibilityNode *s = h.node(Role::Slider, u"Rozmiar");
    QVERIFY(s && s->hasRange);
    QCOMPARE(s->range.value, 40.0f);
    QCOMPARE(s->range.min, 0.0f);
    QCOMPARE(s->range.max, 100.0f);
    QCOMPARE(s->range.step, 5.0f);
    QVERIFY(s->actions & actionBit(AccessibilityAction::Increment));
    QVERIFY(h.window().performAccessibilityAction(s->id, AccessibilityAction::Increment));
    h.tw.settle();
    QCOMPARE(h.state().value, 45.0f);
    QVERIFY(h.window().performAccessibilityAction(h.node(Role::Slider)->id, AccessibilityAction::Decrement));
    h.tw.settle();
    QCOMPARE(h.state().value, 40.0f);
    AccessibilityActionRequest set{AccessibilityAction::SetValue, {}, {}, 72, {}};
    QVERIFY(h.window().performAccessibilityAction(h.node(Role::Slider)->id, set));
    h.tw.settle();
    QCOMPARE(h.state().value, 70.0f); // (on a step)
    QCOMPARE(h.node(Role::Slider)->range.value, 70.0f);
    // Its value in words: the number as it is shown, unless the caller says it (a label's "70 %").
    QCOMPARE(str(h.node(Role::Slider)->valueText), u"70"_s);
    QVERIFY2(h.dump().contains(u"slider \"Rozmiar tekstu\" = 70 valueText=\"70\""_s), qPrintable(h.dump()));
    h.view.update(h.app, [](View &v, Context<View> &c) {
        v.valueText = u"70 % — średni";
        c.notify();
    });
    h.tw.settle();
    QCOMPARE(str(h.node(Role::Slider)->valueText), u"70 % — średni"_s);
    QCOMPARE(h.node(Role::Slider)->range.value, 70.0f);
}

void TestAtramentControls::sliderValueTexts_data()
{
    QTest::addColumn<float>("value");
    QTest::addColumn<float>("step");
    QTest::addColumn<QString>("expected");
    // As many decimals as the step has, no zeros after them; no step: up to two.
    QTest::newRow("whole steps") << 40.0f << 5.0f << u"40"_s;
    QTest::newRow("between whole steps") << 40.4f << 5.0f << u"40"_s;
    QTest::newRow("a tenth") << 0.5f << 0.1f << u"0.5"_s;
    QTest::newRow("a tenth, float's error") << 0.1f + 0.2f << 0.1f << u"0.3"_s;
    QTest::newRow("quarters") << 1.25f << 0.25f << u"1.25"_s;
    QTest::newRow("quarters, a whole one") << 2.0f << 0.25f << u"2"_s;
    QTest::newRow("no step") << 1.02f << 0.0f << u"1.02"_s;
    QTest::newRow("no step, a third") << 1.0f / 3 << 0.0f << u"0.33"_s;
    QTest::newRow("negative") << -2.5f << 0.5f << u"-2.5"_s;
    QTest::newRow("negative zero") << -0.001f << 0.5f << u"0"_s;
    QTest::newRow("large") << 1234567.0f << 1.0f << u"1234567"_s;
    QTest::newRow("a fine step") << 0.125f << 0.001f << u"0.125"_s;
    QTest::newRow("finer than thousandths") << 0.12345f << 0.00001f << u"0.123"_s;
}

void TestAtramentControls::sliderValueTexts()
{
    QFETCH(float, value);
    QFETCH(float, step);
    QFETCH(QString, expected);
    QCOMPARE(str(sliderValueText(value, step)), expected);
}

void TestAtramentControls::sliderValues_data()
{
    QTest::addColumn<float>("x");
    QTest::addColumn<float>("min");
    QTest::addColumn<float>("max");
    QTest::addColumn<float>("step");
    QTest::addColumn<float>("expected");
    // A track from 100 to 300 px.
    QTest::newRow("start") << 100.0f << 0.0f << 10.0f << 1.0f << 0.0f;
    QTest::newRow("before the start") << 20.0f << 0.0f << 10.0f << 1.0f << 0.0f;
    QTest::newRow("middle") << 200.0f << 0.0f << 10.0f << 1.0f << 5.0f;
    QTest::newRow("rounded to a step") << 213.0f << 0.0f << 10.0f << 1.0f << 6.0f;
    QTest::newRow("end") << 300.0f << 0.0f << 10.0f << 1.0f << 10.0f;
    QTest::newRow("past the end") << 900.0f << 0.0f << 10.0f << 1.0f << 10.0f;
    QTest::newRow("a range off zero") << 150.0f << 12.0f << 20.0f << 2.0f << 14.0f;
    QTest::newRow("no step") << 150.0f << 0.0f << 1.0f << 0.0f << 0.25f;
    QTest::newRow("a step not dividing the range") << 300.0f << 0.0f << 10.0f << 3.0f << 9.0f;
    QTest::newRow("a track of no width") << 200.0f << 4.0f << 10.0f << 1.0f << 4.0f;
}

void TestAtramentControls::sliderValues()
{
    QFETCH(float, x);
    QFETCH(float, min);
    QFETCH(float, max);
    QFETCH(float, step);
    QFETCH(float, expected);
    const Rect track = QByteArray(QTest::currentDataTag()) == "a track of no width" ? Rect::fromLTRB(200, 0, 200, 20)
                                                                                    : Rect::fromLTRB(100, 0, 300, 20);
    QCOMPARE(sliderValueAt(x, track, min, max, step), expected);
}

void TestAtramentControls::sliderKeys_data()
{
    QTest::addColumn<QString>("key");
    QTest::addColumn<float>("value");
    QTest::addColumn<float>("step");
    QTest::addColumn<float>("expected");
    // A range of 0–2.
    QTest::newRow("left") << u"left"_s << 1.0f << 0.5f << 0.5f;
    QTest::newRow("down") << u"down"_s << 1.0f << 0.5f << 0.5f;
    QTest::newRow("right") << u"right"_s << 1.0f << 0.5f << 1.5f;
    QTest::newRow("up") << u"up"_s << 1.0f << 0.5f << 1.5f;
    QTest::newRow("pagedown") << u"pagedown"_s << 1.8f << 0.1f << 0.8f;
    QTest::newRow("pageup clamped") << u"pageup"_s << 1.8f << 0.1f << 2.0f;
    QTest::newRow("home") << u"home"_s << 1.3f << 0.1f << 0.0f;
    QTest::newRow("end") << u"end"_s << 0.3f << 0.1f << 2.0f;
    QTest::newRow("no step: a hundredth") << u"right"_s << 1.0f << 0.0f << 1.02f;
    QTest::newRow("no step, down") << u"left"_s << 1.0f << 0.0f << 0.98f;
}

void TestAtramentControls::sliderKeys()
{
    QFETCH(QString, key);
    QFETCH(float, value);
    QFETCH(float, step);
    QFETCH(float, expected);
    const std::optional<float> to = sliderAfterKey(key.toStdU16String(), value, 0, 2, step);
    QVERIFY(to);
    QVERIFY2(std::abs(*to - expected) < 1e-4f, qPrintable(QString::number(*to)));
    QVERIFY(!sliderAfterKey(u"a", value, 0, 2, step));
}

void TestAtramentControls::sliderShares()
{
    QCOMPARE(sliderShare(5, 0, 10), 0.5f);
    QCOMPARE(sliderShare(-3, 0, 10), 0.0f);
    QCOMPARE(sliderShare(13, 0, 10), 1.0f);
    QCOMPARE(sliderShare(4, 4, 4), 0.0f); // (an empty range)
    QCOMPARE(sliderShare(6, 2, 10), 0.5f);
}

void TestAtramentControls::segmentKeys_data()
{
    QTest::addColumn<QString>("key");
    QTest::addColumn<int>("selected");
    QTest::addColumn<int>("expected");
    QTest::newRow("right") << u"right"_s << 0 << 1;
    QTest::newRow("right at the end") << u"right"_s << 2 << 2;
    QTest::newRow("left") << u"left"_s << 2 << 1;
    QTest::newRow("left at the start") << u"left"_s << 0 << 0;
    QTest::newRow("home") << u"home"_s << 2 << 0;
    QTest::newRow("end") << u"end"_s << 0 << 2;
    QTest::newRow("another key") << u"a"_s << 1 << -1;
}

void TestAtramentControls::segmentKeys()
{
    QFETCH(QString, key);
    QFETCH(int, selected);
    QFETCH(int, expected);
    QCOMPARE(segmentAfterKey(key.toStdU16String(), selected, 3), expected);
}

void TestAtramentControls::spinnerStandsStillWithReducedMotion()
{
    auto platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({40, 40}, 1);
    Window &w = app.openWindow(tw, app.newEntity<Spinning>());
    auto frameAfter = [&](std::chrono::milliseconds by) {
        platform->advanceClock(by);
        w.refresh();
        tw.settle();
        return snapshot(tw);
    };
    // It turns: a third of a turn later the arc is elsewhere, a whole turn later where it was.
    const QByteArray first = frameAfter(std::chrono::milliseconds(850 * 1000));
    QCOMPARE(frameAfter(std::chrono::milliseconds(283)) == first, false);
    QCOMPARE(frameAfter(std::chrono::milliseconds(850 - 283)), first);
    // Animations off: a still frame whatever the clock says — the arc from the top, clockwise.
    tw.setAppearance(Appearance{false, true, false, 1});
    const QByteArray still = frameAfter(std::chrono::milliseconds(283));
    QCOMPARE(still, first);
    QCOMPARE(frameAfter(std::chrono::milliseconds(100)), still);
    QCOMPARE(frameAfter(std::chrono::milliseconds(517)), still);
    const Pixel top = tw.pixel(20, 6);
    const Pixel bottom = tw.pixel(20, 33);
    QVERIFY2(top.b > 200 && top.r < 60, qPrintable(QString::number(top.r)));
    QVERIFY2(bottom.r > 150, qPrintable(QString::number(bottom.r))); // the faint ring only
}

QTEST_MAIN(TestAtramentControls)
#include "tst_atrament_controls.moc"
