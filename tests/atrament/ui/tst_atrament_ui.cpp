// Atrament's ui layer on the test platform: entities and effects, the frame pipeline, layout and
// painting through the CPU renderer, mouse, keyboard, focus, key bindings, the input-method
// interface, scrolling, long lists, element state, timers.
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QtTest>

#include <memory>

using namespace brulion::atrament;

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        f->addFontFile(dir + "ui/BrulionInter-Regular.ttf");
        f->addFontFile(dir + "ui/BrulionInter-Bold.ttf");
        f->addFontFile(dir + "BrulionEmoji.ttf");
        f->setFallbackFamilies({ u"Brulion Emoji" });
        return f;
    }();
    return fonts;
}

bool near(Pixel p, Color c, int tolerance = 3)
{
    auto ch = [](float v) { return int(v * 255.0f + 0.5f); };
    return std::abs(int(p.r) - ch(c.r)) <= tolerance && std::abs(int(p.g) - ch(c.g)) <= tolerance
            && std::abs(int(p.b) - ch(c.b)) <= tolerance && std::abs(int(p.a) - ch(c.a)) <= tolerance;
}

QByteArray describe(Pixel p)
{
    return QByteArray::number(p.r) + ',' + QByteArray::number(p.g) + ',' + QByteArray::number(p.b) + ','
            + QByteArray::number(p.a);
}

constexpr Color kRed = rgb(0xff0000);
constexpr Color kGreen = rgb(0x00ff00);
constexpr Color kBlue = rgb(0x0000ff);

// A fixture: a test platform, an app with the bundled fonts, one window.
struct Harness {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app { platform, loadFonts() };
    TestWindow &tw;
    explicit Harness(Size size = { 200, 100 }, float scale = 1)
        : tw(platform->newWindow(size, scale))
    {
    }
    template<class T>
    Window &open(const Entity<T> &root)
    {
        Window &w = app.openWindow(tw, root);
        tw.settle();
        return w;
    }
};

// --- views used by the tests

struct Counter {
    int count = 0;
    int clicks = 0;
    AnyElement render(Window &, Context<Counter> &cx)
    {
        return div().sizeFull().bg(white()).child(div()
                        .id(u"button")
                        .absolute()
                        .left(10)
                        .top(10)
                        .w(50)
                        .h(30)
                        .bg(kRed)
                        .hover([](Style &s) { s.background = Background::solid(kGreen); })
                        .cursorPointer()
                        .onClick(cx.listener([](Counter &self, const ClickEvent &, Window &, Context<Counter> &cx) {
                            ++self.count;
                            ++self.clicks;
                            cx.notify();
                        })));
    }
};

// Small buttons (20 × 20) in a row, 10 px apart, from x = 40, y = 40, the third disabled, a fourth
// under the first (y = 70); `overlay`: something that blocks the mouse over the gap between the
// first and the fourth, drawn after them.
struct SmallButtons {
    std::vector<int> clicks = std::vector<int>(4);
    bool overlay = false;
    AnyElement render(Window &, Context<SmallButtons> &cx)
    {
        Div root = div().sizeFull().bg(white());
        for (int i = 0; i < 4; ++i)
            std::move(root).child(
                    div().id(ElementId::number(std::uint64_t(i)))
                            .absolute()
                            .left(i == 3 ? 40 : 40 + 30 * float(i))
                            .top(i == 3 ? 70 : 40)
                            .w(20)
                            .h(20)
                            .role(Role::Button)
                            .ariaLabel(i == 0   ? u"a"
                                       : i == 1 ? u"b"
                                       : i == 2 ? u"c"
                                                : u"d")
                            .disabled(i == 2)
                            .onClick(cx.listener([i](SmallButtons &self, const ClickEvent &, Window &,
                                                     Context<SmallButtons> &) { ++self.clicks[std::size_t(i)]; })));
        if (overlay)
            std::move(root).child(div().absolute().left(30).top(61).w(40).h(8).blockMouse());
        return std::move(root);
    }
};

struct Row {
    AnyElement render(Window &, Context<Row> &)
    {
        return div()
                .sizeFull()
                .flexRow()
                .gap(10)
                .p(10)
                .bg(white())
                .child(div().w(30).hFull().bg(kRed))
                .child(div().flex1().hFull().bg(kGreen))
                .child(div().w(30).hFull().bg(kBlue));
    }
};

struct Model {
    int value = 0;
};
struct ModelEvent {
    int value;
};

struct Watcher {
    Entity<Model> model;
    int seen = 0;
    int events = 0;
    std::vector<Subscription> subscriptions;
    Watcher(Context<Watcher> &cx, Entity<Model> m)
        : model(std::move(m))
    {
        subscriptions.push_back(cx.observe(model, [](Watcher &self, Context<Watcher> &) { ++self.seen; }));
        subscriptions.push_back(cx.subscribe<ModelEvent>(
                model, [](Watcher &self, const ModelEvent &e, Context<Watcher> &) { self.events += e.value; }));
    }
};

// Drag and drop: a files' target (left, 0–100) taking file lists as a copy, a text target (right,
// 100–200) taking plain text as a move, a draggable note (bottom left, y 60–90) dragging its text.
struct DropTargets {
    std::vector<std::string> files;
    std::u16string text;
    std::vector<DropAction> ended; // the note's drags, as their drops ended them
    AnyElement render(Window &, Context<DropTargets> &cx)
    {
        const auto offers = [](const DragOffer &o, std::string_view mime) {
            return std::find(o.mimeTypes.begin(), o.mimeTypes.end(), mime) != o.mimeTypes.end();
        };
        return div()
                .sizeFull()
                .relative()
                .child(div().absolute()
                               .left(0)
                               .top(0)
                               .w(100)
                               .h(50)
                               .onDragOver([offers](const DragOffer &o, Point, Window &, App &) {
                                   return offers(o, "text/uri-list") ? DropAction::Copy : DropAction::None;
                               })
                               .onDrop([entity = cx.entity()](const DragData &d, DropAction, Point, Window &,
                                                              App &app) {
                                   entity.update(app,
                                                 [&d](DropTargets &t, Context<DropTargets> &) { t.files = d.files; });
                                   return !d.files.empty();
                               }))
                .child(div().absolute()
                               .left(100)
                               .top(0)
                               .w(100)
                               .h(50)
                               .onDragOver([offers](const DragOffer &o, Point, Window &, App &) {
                                   return offers(o, "text/plain") ? DropAction::Move : DropAction::None;
                               })
                               .onDrop([entity = cx.entity()](const DragData &d, DropAction a, Point, Window &,
                                                              App &app) {
                                   std::u16string plain;
                                   for (const auto &[mime, value] : d.texts)
                                       if (mime == "text/plain")
                                           plain = value + (a == DropAction::Move ? u" (move)" : u"");
                                   entity.update(app,
                                                 [&plain](DropTargets &t, Context<DropTargets> &) { t.text = plain; });
                                   return !plain.empty();
                               }))
                .child(div().absolute()
                               .left(150)
                               .top(60)
                               .w(40)
                               .h(30) // shows a drag over it, takes no drop
                               .onDragOver([](const DragOffer &, Point, Window &, App &) { return DropAction::Link; }))
                .child(div().absolute()
                               .left(0)
                               .top(60)
                               .w(100)
                               .h(30)
                               // (its right end a button of its own: a press there is the button's)
                               .child(div().absolute().left(80).top(0).w(20).h(30).onMouseDown(
                                       MouseButton::Left,
                                       [](const MouseDownEvent &, Window &w, App &) { w.stopPropagation(); }))
                               .draggable(DragData{{{"text/plain", u"zażółć"}}, {}},
                                          dropActions({DropAction::Copy, DropAction::Move}),
                                          [entity = cx.entity()](DropAction a, Window &, App &app) {
                                              entity.update(app, [a](DropTargets &t, Context<DropTargets> &) {
                                                  t.ended.push_back(a);
                                              });
                                          }));
    }
};

// A field shown only once asked (a popup's, a rename's): focused in the same update it appears.
struct LateField {
    FocusHandle focus;
    bool shown = false;
    std::vector<std::u16string> log;
    explicit LateField(Context<LateField> &cx) : focus(cx.newFocusHandle()) { }
    AnyElement render(Window &, Context<LateField> &cx)
    {
        return div().sizeFull().when(shown, [&](Div &&d) {
            return std::move(d).child(div().w(100).h(30).trackFocus(focus).onKeyDown(
                    cx.listener([](LateField &self, const KeyDownEvent &e, Window &, Context<LateField> &) {
                        self.log.push_back(u"key:" + e.keystroke.toString());
                    })));
        });
    }
};

struct Keys {
    FocusHandle focus;
    std::vector<std::u16string> log;
    explicit Keys(Context<Keys> &cx)
        : focus(cx.newFocusHandle())
    {
    }
    AnyElement render(Window &, Context<Keys> &cx)
    {
        return div()
                .sizeFull()
                .keyContext(u"Workspace")
                .onAction(u"workspace::save", cx.listener([](Keys &self, Window &, Context<Keys> &) {
                    self.log.push_back(u"save");
                }))
                .child(div()
                                .id(u"editor")
                                .w(100)
                                .h(50)
                                .trackFocus(focus)
                                .keyContext(u"Editor")
                                .onKeyDown(cx.listener(
                                        [](Keys &self, const KeyDownEvent &e, Window &, Context<Keys> &) {
                                            self.log.push_back(u"key:" + e.keystroke.toString());
                                        }))
                                .onAction(u"editor::bold", cx.listener([](Keys &self, Window &, Context<Keys> &) {
                                    self.log.push_back(u"bold");
                                })));
    }
};

// Two siblings: one listens to keys of its own (or handles an action), the other has the focus —
// keys reach the focused one's path only, never its sibling's listeners.
enum class SiblingListens { KeyDown, KeyUp, CaptureKeyDown, Action };

struct Siblings {
    SiblingListens listens;
    FocusHandle focus;
    int heard = 0, focusedHeard = 0;
    Siblings(Context<Siblings> &cx, SiblingListens l) : listens(l), focus(cx.newFocusHandle()) { }
    AnyElement render(Window &, Context<Siblings> &cx)
    {
        Div other = div().id(u"other").w(100).h(40);
        switch (listens) {
        case SiblingListens::KeyDown:
            std::move(other).onKeyDown(
                    cx.listener([](Siblings &s, const KeyDownEvent &, Window &, Context<Siblings> &) { ++s.heard; }));
            break;
        case SiblingListens::KeyUp:
            std::move(other).onKeyUp(
                    cx.listener([](Siblings &s, const KeyUpEvent &, Window &, Context<Siblings> &) { ++s.heard; }));
            break;
        case SiblingListens::CaptureKeyDown:
            std::move(other).captureKeyDown(
                    cx.listener([](Siblings &s, const KeyDownEvent &, Window &, Context<Siblings> &) { ++s.heard; }));
            break;
        case SiblingListens::Action:
            std::move(other).onAction(u"lista::nowa",
                                      cx.listener([](Siblings &s, Window &, Context<Siblings> &) { ++s.heard; }));
            break;
        }
        return div()
                .sizeFull()
                .flexCol()
                .child(std::move(other))
                .child(div().id(u"field").w(100).h(40).trackFocus(focus).onKeyDown(cx.listener(
                        [](Siblings &s, const KeyDownEvent &, Window &, Context<Siblings> &) { ++s.focusedHeard; })));
    }
};

// A key context of its own around the focused field (nothing else on it): its bindings apply there,
// not to a field outside it.
struct ContextAround {
    FocusHandle inside, outside;
    int added = 0;
    explicit ContextAround(Context<ContextAround> &cx) : inside(cx.newFocusHandle()), outside(cx.newFocusHandle()) { }
    AnyElement render(Window &, Context<ContextAround> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .onAction(u"lista::nowa",
                          cx.listener([](ContextAround &c, Window &, Context<ContextAround> &) { ++c.added; }))
                .child(div().keyContext(u"Lista").child(div().id(u"in").w(100).h(30).trackFocus(inside)))
                .child(div().id(u"out").w(100).h(30).trackFocus(outside));
    }
};

// A faded box and the box after it, which is not.
struct Faded {
    AnyElement render(Window &, Context<Faded> &)
    {
        return div()
                .sizeFull()
                .bg(white())
                .flexRow()
                .child(div().w(40).h(40).opacity(0.5f).child(div().w(40).h(40).bg(kRed)))
                .child(div().w(40).h(40).bg(kBlue));
    }
};

// An editor around a field: the outer element sees the keys first (captureKeyDown) and keeps
// Enter from the field; every other key reaches the field's own listener.
struct Capture {
    FocusHandle focus;
    std::vector<std::u16string> log;
    explicit Capture(Context<Capture> &cx)
        : focus(cx.newFocusHandle())
    {
    }
    AnyElement render(Window &, Context<Capture> &cx)
    {
        return div()
                .sizeFull()
                .captureKeyDown(cx.listener([](Capture &self, const KeyDownEvent &e, Window &w, Context<Capture> &) {
                    self.log.push_back(u"capture:" + e.keystroke.toString());
                    if (e.keystroke.key == u"enter")
                        w.stopPropagation();
                }))
                .onKeyDown(cx.listener([](Capture &self, const KeyDownEvent &e, Window &, Context<Capture> &) {
                    self.log.push_back(u"outer:" + e.keystroke.toString());
                }))
                .child(div()
                                .id(u"field")
                                .w(100)
                                .h(50)
                                .trackFocus(focus)
                                .onKeyDown(cx.listener(
                                        [](Capture &self, const KeyDownEvent &e, Window &, Context<Capture> &) {
                                            self.log.push_back(u"field:" + e.keystroke.toString());
                                        })));
    }
};

// A minimal text field: its own InputHandler over a string.
struct Field {
    FocusHandle focus;
    std::u16string text;
    InputHandler::Selection selection;
    std::optional<Range> marked;
    explicit Field(Context<Field> &cx)
        : focus(cx.newFocusHandle())
    {
    }

    struct Handler final : InputHandler {
        App *app;
        EntityId id;
        Field *field() { return app->tryGet<Field>(id); }
        std::u16string textForRange(Range r) override
        {
            return field()->text.substr(std::size_t(r.start), std::size_t(r.length()));
        }
        int textLength() override { return int(field()->text.size()); }
        std::optional<Selection> selection() override { return field()->selection; }
        std::optional<Range> markedRange() override { return field()->marked; }
        void replaceText(std::optional<Range> r, std::u16string_view t) override
        {
            Field *f = field();
            const Range range = r ? *r : (f->marked ? *f->marked : f->selection.range());
            f->text.replace(std::size_t(range.start), std::size_t(range.length()), t);
            const int caret = range.start + int(t.size());
            f->selection = { caret, caret };
            f->marked.reset();
            app->notify(id);
        }
        void replaceAndMarkText(std::optional<Range> r, std::u16string_view t, std::optional<Range>) override
        {
            Field *f = field();
            const Range range = r ? *r : (f->marked ? *f->marked : f->selection.range());
            f->text.replace(std::size_t(range.start), std::size_t(range.length()), t);
            f->marked = Range { range.start, range.start + int(t.size()) };
            const int caret = range.start + int(t.size());
            f->selection = { caret, caret };
            app->notify(id);
        }
        void unmarkText() override { field()->marked.reset(); }
        void setSelection(Selection s) override { field()->selection = s; }
        std::optional<Rect> boundsForRange(Range) override { return Rect::fromXYWH(0, 0, 10, 10); }
        std::optional<int> offsetForPoint(Point) override { return 0; }
    };

    struct FieldElement final : Element {
        FocusHandle focus;
        App *app = nullptr;
        EntityId id = 0;
        NodeId requestLayout(Window &w, App &) override
        {
            LayoutStyle s;
            s.width = Length::px(100);
            s.height = Length::px(20);
            return w.requestLayout(s, {});
        }
        void paint(Rect, Window &w, App &) override
        {
            auto *h = Arena::current()->make<Handler>();
            h->app = app;
            h->id = id;
            w.handleInput(focus, h);
        }
    };

    AnyElement render(Window &, Context<Field> &cx)
    {
        FieldElement e;
        e.focus = focus;
        e.app = &cx.app();
        e.id = cx.entityId();
        return div().sizeFull().trackFocus(focus).child(std::move(e));
    }
};

struct Scroller {
    AnyElement render(Window &, Context<Scroller> &)
    {
        ArenaVector<AnyElement> rows;
        for (int i = 0; i < 20; ++i)
            rows.push_back(div().h(50).flexShrink0().bg(i % 2 ? kRed : kBlue));
        return div().id(u"scroller").sizeFull().flexCol().overflowYScroll().hideScrollbar().children(rows);
    }
};

struct BigList {
    int rendered = 0;
    std::size_t count = 100000;
    AnyElement render(Window &, Context<BigList> &cx)
    {
        BigList *self = this;
        (void)cx;
        return div().sizeFull().flexCol().child(
                uniformList(u"rows", count, [self](std::size_t i, Window &, App &) -> AnyElement {
                    ++self->rendered;
                    return div().h(20).bg(i % 2 ? kRed : kGreen);
                }).itemHeight(20).flex1());
    }
};

struct Labels {
    std::u16string label = u"Zażółć gęślą jaźń";
    float width = 300;
    AnyElement render(Window &, Context<Labels> &)
    {
        return div().sizeFull().bg(white()).p(4).child(
                div().w(width).textSize(16).textColor(black()).child(std::u16string_view(label)));
    }
};

struct Stateful {
    bool show = true;
    AnyElement render(Window &, Context<Stateful> &)
    {
        if (!show)
            return div().sizeFull();
        return div().sizeFull().child(div()
                        .id(u"inner")
                        .w(50)
                        .h(50)
                        .bg(kRed)
                        .hover([](Style &s) { s.background = Background::solid(kGreen); }));
    }
};

// The window's appearance and safe area as a view uses them: dark or light, its bar below the top
// inset and above the bottom one (edge to edge: the background goes under the system's bars).
struct Looks {
    Appearance seen;
    Edges insets;
    AnyElement render(Window &w, Context<Looks> &)
    {
        seen = w.appearance();
        insets = w.safeArea();
        return div()
                .sizeFull()
                .flexCol()
                .bg(seen.dark ? black() : white())
                .pt(insets.top)
                .child(div().wFull().h(10).bg(kRed))
                .child(div().flex1())
                .child(div().wFull().h(insets.bottom).flexShrink0().bg(kBlue));
    }
};

} // namespace

Q_DECLARE_METATYPE(SiblingListens)

namespace {

// A line with a character its first font lacks (the browser's first frame, before the rest of the
// fonts arrive).
struct Greeting {
    TextLayoutHandle handle;
    AnyElement render(Window &, Context<Greeting> &)
    {
        return div()
                .sizeFull()
                .bg(white())
                .textColor(black())
                .fontFamily(u"Brulion Inter")
                .child(Text(u"Cześć 😀").trackLayout(handle));
    }
};

std::shared_ptr<const std::vector<std::uint8_t>> fontBytes(const char *relative)
{
    QFile file(QStringLiteral(BRULION_SOURCE_DIR "/assets/fonts/") + QLatin1String(relative));
    if (!file.open(QIODevice::ReadOnly))
        return {};
    const QByteArray bytes = file.readAll();
    return std::make_shared<const std::vector<std::uint8_t>>(bytes.begin(), bytes.end());
}

} // namespace

class TestAtramentUi : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void keystrokeParse_data();
    void keystrokeParse();
    void entitiesLiveAndDie();
    void observeAndSubscribe();
    void timersOnTheVirtualClock();
    void paintsTheTree();
    void flexRowLayout();
    void clickAndHover();
    void releaseOutsideIsNoClick();
    void cursorFollowsHover();
    void smallTargetsGrowToTheMinimum();
    void nearestGrownTargetTakesTheTap();
    void growingStopsAtWhatBlocks();
    void growingOnlyWherePlatformAsks();
    void grownTargetsForScreenReaders();
    void keysFocusAndBindings();
    void keyBeforeTheFrameReachesTheNewFocus();
    void dragOverAsksTheElementUnderIt();
    void dropGivesTheData();
    void draggableStartsPastTheSlop();
    void hitboxesOnlyWhereInputIsTaken();
    void keySequences();
    void captureSeesKeysFirst();
    void siblingsKeepTheirKeys_data();
    void siblingsKeepTheirKeys();
    void contextAroundTheFocus();
    void fontsAddedDrawTheNextFrame();
    void opacityFadesItsBoxOnly();
    void inputHandlerTyping();
    void wheelScrolls();
    void uniformListIsVirtual();
    void textWrapsInNarrowColumn();
    void scaleFactorDoublesPixels();
    void elementStateFollowsElement();
    void steadyFrameAllocatesNothingNew();
    void imageFit();
    void appearanceDrawsAFrame();
    void safeAreaReachesViews();
    void shareGoesToThePlatform();
    void platformDefaultsChangeNothing();
    void damageOfAFrame();
    void cursorFollowsAFrameUnderAStillPointer();
    void noFrameInsideTheAccessibilityCall();
    void pinchToTheElementUnderItsCenter();
    void fingersPinchingLeaveNoHover();
    void wheelTakenOnlyWhenUsed();
    void pressTakenOnlyWhereSomethingTakesIt();
};

void TestAtramentUi::keystrokeParse_data()
{
    QTest::addColumn<QString>("text");
    QTest::addColumn<bool>("valid");
    QTest::addColumn<QString>("canonical");
    QTest::addColumn<QString>("keyChar");
    QTest::newRow("letter") << "a" << true << "a" << "a";
    QTest::newRow("shift letter") << "shift-a" << true << "shift-a" << "A";
    QTest::newRow("ctrl") << "ctrl-s" << true << "ctrl-s" << "";
    QTest::newRow("order") << "shift-ctrl-z" << true << "ctrl-shift-z" << "";
    QTest::newRow("minus") << "-" << true << "-" << "-";
    QTest::newRow("ctrl minus") << "ctrl--" << true << "ctrl--" << "";
    QTest::newRow("named") << "enter" << true << "enter" << "";
    QTest::newRow("space") << "space" << true << "space" << " ";
    QTest::newRow("polish") << "ż" << true << "ż" << "ż";
    QTest::newRow("dangling") << "ctrl-" << false << "" << "";
    QTest::newRow("unknown modifier") << "hyper-a" << false << "" << "";
    QTest::newRow("empty") << "" << false << "" << "";
}

void TestAtramentUi::keystrokeParse()
{
    QFETCH(QString, text);
    QFETCH(bool, valid);
    QFETCH(QString, canonical);
    QFETCH(QString, keyChar);
    const auto k = Keystroke::parse(std::u16string_view(reinterpret_cast<const char16_t *>(text.utf16()), text.size()));
    QCOMPARE(k.has_value(), valid);
    if (!k)
        return;
    QCOMPARE(QString::fromStdU16String(k->toString()), canonical);
    QCOMPARE(QString::fromStdU16String(k->keyChar), keyChar);
    QCOMPARE(Keystroke::parseSequence(u"ctrl-k ctrl-s").size(), std::size_t(2));
    QVERIFY(Keystroke::parseSequence(u"ctrl-k hyper-s").empty());
}

void TestAtramentUi::entitiesLiveAndDie()
{
    auto platform = std::make_shared<TestPlatform>();
    App app(platform, loadFonts());
    bool released = false;
    WeakEntity<Model> weak;
    Subscription onRelease;
    {
        Entity<Model> m = app.newEntity<Model>();
        m.update(app, [](Model &model, Context<Model> &) { model.value = 7; });
        QCOMPARE(m.read(app).value, 7);
        weak = m.downgrade();
        QVERIFY(weak.upgrade().has_value());
        onRelease = app.onRelease(m.id(), [&](App &) { released = true; });
        Entity<Model> copy = m;
        QCOMPARE(app.entityCount(), std::size_t(1));
    }
    // The last handle is gone: released when that update ended.
    QVERIFY(released);
    QVERIFY(!weak.upgrade());
    QCOMPARE(app.entityCount(), std::size_t(0));
    QVERIFY(!weak.update(app, [](Model &, Context<Model> &) { }));
    // A new entity reuses the slot under another generation: the old weak handle stays dead.
    Entity<Model> other = app.newEntity<Model>();
    QVERIFY(!weak.upgrade());
    QVERIFY(other.downgrade().upgrade());
}

void TestAtramentUi::observeAndSubscribe()
{
    auto platform = std::make_shared<TestPlatform>();
    App app(platform, loadFonts());
    Entity<Model> model = app.newEntity<Model>();
    Entity<Watcher> watcher = app.newEntity<Watcher>(model);
    model.update(app, [](Model &m, Context<Model> &cx) {
        m.value = 1;
        cx.notify();
        cx.notify(); // coalesced: one notification per update
        cx.emit(ModelEvent { 5 });
    });
    QCOMPARE(watcher.read(app).seen, 1);
    QCOMPARE(watcher.read(app).events, 5);
    // Notifications are effects: they run when the outermost update ends.
    app.update([&] {
        model.update(app, [](Model &, Context<Model> &cx) { cx.notify(); });
        QCOMPARE(watcher.read(app).seen, 1);
    });
    QCOMPARE(watcher.read(app).seen, 2);
    // A watcher gone: its subscriptions go with it.
    watcher = {};
    model.update(app, [](Model &, Context<Model> &cx) { cx.notify(); });
    QCOMPARE(app.entityCount(), std::size_t(1));
}

void TestAtramentUi::timersOnTheVirtualClock()
{
    auto platform = std::make_shared<TestPlatform>();
    App app(platform, loadFonts());
    int fired = 0;
    Subscription a = app.setTimeout(std::chrono::milliseconds(100), [&](App &) { ++fired; });
    Subscription b = app.setTimeout(std::chrono::milliseconds(50), [&](App &) { fired += 10; });
    platform->advanceClock(std::chrono::milliseconds(60));
    QCOMPARE(fired, 10);
    b = {};
    { Subscription c = app.setTimeout(std::chrono::milliseconds(10), [&](App &) { fired += 100; }); } // dropped
    platform->advanceClock(std::chrono::milliseconds(60));
    QCOMPARE(fired, 11);
    QCOMPARE(platform->pendingTimers(), std::size_t(0));
}

void TestAtramentUi::paintsTheTree()
{
    Harness h;
    h.open(h.app.newEntity<Counter>());
    QVERIFY(h.tw.framesPresented() >= 1);
    QVERIFY2(near(h.tw.pixel(30, 25), kRed), describe(h.tw.pixel(30, 25)).constData());
    QVERIFY(near(h.tw.pixel(150, 80), white()));
    QVERIFY(near(h.tw.pixel(9, 25), white())); // left of the button
}

void TestAtramentUi::flexRowLayout()
{
    Harness h({ 200, 50 });
    h.open(h.app.newEntity<Row>());
    // p(10): red 10–40, gap 10, green 50–150, gap, blue 160–190.
    QVERIFY(near(h.tw.pixel(5, 25), white()));
    QVERIFY(near(h.tw.pixel(12, 25), kRed));
    QVERIFY(near(h.tw.pixel(39, 25), kRed));
    QVERIFY(near(h.tw.pixel(45, 25), white()));
    QVERIFY(near(h.tw.pixel(52, 25), kGreen));
    QVERIFY(near(h.tw.pixel(148, 25), kGreen));
    QVERIFY(near(h.tw.pixel(155, 25), white()));
    QVERIFY2(near(h.tw.pixel(165, 25), kBlue), describe(h.tw.pixel(165, 25)).constData());
    QVERIFY(near(h.tw.pixel(195, 25), white()));
    QVERIFY(near(h.tw.pixel(100, 5), white())); // top padding
}

void TestAtramentUi::clickAndHover()
{
    Harness h;
    Entity<Counter> counter = h.app.newEntity<Counter>();
    h.open(counter);
    QVERIFY(near(h.tw.pixel(30, 25), kRed));
    h.tw.simulateMouseMove({ 30, 25 });
    QVERIFY2(near(h.tw.pixel(30, 25), kGreen), describe(h.tw.pixel(30, 25)).constData());
    h.tw.simulateClick({ 30, 25 });
    QCOMPARE(counter.read(h.app).count, 1);
    h.tw.simulateClick({ 30, 25 });
    QCOMPARE(counter.read(h.app).count, 2);
    h.tw.simulateClick({ 150, 80 }); // outside
    QCOMPARE(counter.read(h.app).count, 2);
    // Hover goes when the pointer leaves.
    QVERIFY(near(h.tw.pixel(30, 25), white()) == false);
    QVERIFY(near(h.tw.pixel(30, 25), kRed));
    h.tw.simulateMouseMove({ 30, 25 });
    h.tw.simulateMouseExit();
    QVERIFY(near(h.tw.pixel(30, 25), kRed));
}

void TestAtramentUi::releaseOutsideIsNoClick()
{
    Harness h;
    Entity<Counter> counter = h.app.newEntity<Counter>();
    h.open(counter);
    h.tw.simulateMouseMove({ 30, 25 });
    h.tw.simulateMouseDown({ 30, 25 });
    h.tw.simulateMouseMove({ 150, 80 }, MouseButton::Left);
    h.tw.simulateMouseUp({ 150, 80 });
    QCOMPARE(counter.read(h.app).count, 0);
    // Pressed outside, released over it: no click either.
    h.tw.simulateMouseDown({ 150, 80 });
    h.tw.simulateMouseMove({ 30, 25 }, MouseButton::Left);
    h.tw.simulateMouseUp({ 30, 25 });
    QCOMPARE(counter.read(h.app).count, 0);
}

void TestAtramentUi::cursorFollowsHover()
{
    Harness h;
    h.open(h.app.newEntity<Counter>());
    h.tw.simulateMouseMove({ 30, 25 });
    QCOMPARE(h.tw.cursor(), CursorStyle::PointingHand);
    h.tw.simulateMouseMove({ 150, 80 });
    QCOMPARE(h.tw.cursor(), CursorStyle::Arrow);
}

void TestAtramentUi::keysFocusAndBindings()
{
    Harness h;
    h.app.keymap().bind(u"ctrl-b", u"editor::bold", u"Editor");
    h.app.keymap().bind(u"ctrl-s", u"workspace::save", u"Workspace");
    Entity<Keys> keys = h.app.newEntity<Keys>();
    Window &w = h.open(keys);
    // Nothing focused: keys reach no element and no context's bindings (as in GPUI).
    h.tw.simulateKeystrokes(u"x ctrl-s");
    QVERIFY(keys.read(h.app).log.empty());
    // A click focuses the editor.
    h.tw.simulateClick({ 20, 20 });
    QVERIFY(keys.read(h.app).focus.isFocused(w));
    h.tw.simulateKeystrokes(u"x ctrl-b ctrl-s");
    // The element's own listener sees every key first (bubbling from it), then the bindings of
    // the deepest context that has one apply.
    const std::vector<std::u16string> expected { u"key:x", u"key:ctrl-b", u"bold", u"key:ctrl-s", u"save" };
    QCOMPARE(keys.read(h.app).log, expected);
    QVERIFY(w.dispatchAction(u"editor::bold"));
    QVERIFY(!w.dispatchAction(u"nothing::here"));
    w.blur();
    h.tw.settle();
    QVERIFY(!keys.read(h.app).focus.isFocused(w));
}

// A key typed right after an element is focused that the drawn frame does not have yet (a field
// shown and focused in one update, the key before the next frame — the Linux platform's report):
// the window draws that frame first, so the key reaches the field, not the old focus path.
void TestAtramentUi::keyBeforeTheFrameReachesTheNewFocus()
{
    Harness h;
    Entity<LateField> view = h.app.newEntity<LateField>();
    Window &w = h.open(view);
    view.update(h.app, [&w](LateField &v, Context<LateField> &cx) {
        v.shown = true;
        cx.notify();
        w.focus(v.focus);
    });
    // (No settle: the frame with the field is not drawn yet.)
    h.tw.simulateKeystrokes(u"x");
    QCOMPARE(view.read(h.app).log, std::vector<std::u16string>{u"key:x"});
}

// The platform's minimum hit size (Android's 48 dp): a press just outside a small button's drawn
// box, within the minimum around its centre, is the button's; the drawing stays.
void TestAtramentUi::smallTargetsGrowToTheMinimum()
{
    Harness h({200, 100});
    h.platform->setMinimumHitSize(48);
    Entity<SmallButtons> view = h.app.newEntity<SmallButtons>();
    h.open(view);
    h.tw.simulateClick({50, 28}); // 12 px above the first button's top, inside 48 around its centre
    QCOMPARE(view.read(h.app).clicks[0], 1);
    h.tw.simulateClick({34, 50}); // 6 px left of it
    QCOMPARE(view.read(h.app).clicks[0], 2);
    h.tw.simulateClick({50, 12}); // beyond the minimum: nothing
    QCOMPARE(view.read(h.app).clicks[0], 2);
    // Above and below: the first and the fourth, 10 px apart — the nearer one.
    h.tw.simulateClick({50, 62});
    QCOMPARE(view.read(h.app).clicks[0], 3);
    h.tw.simulateClick({50, 68});
    QCOMPARE(view.read(h.app).clicks[3], 1);
    QCOMPARE(view.read(h.app).clicks[1], 0);
}

// Two grown boxes overlap in the gap between two buttons: the nearer button's drawn box wins (the
// growth stops halfway); a disabled button does not grow.
void TestAtramentUi::nearestGrownTargetTakesTheTap()
{
    Harness h({200, 100});
    h.platform->setMinimumHitSize(48);
    Entity<SmallButtons> view = h.app.newEntity<SmallButtons>();
    h.open(view);
    h.tw.simulateClick({62, 50}); // 2 px right of the first, 8 px left of the second
    h.tw.simulateClick({68, 50}); // 8 px right of the first, 2 px left of the second
    QCOMPARE(view.read(h.app).clicks[0], 1);
    QCOMPARE(view.read(h.app).clicks[1], 1);
    h.tw.simulateClick({98, 50}); // 2 px left of the disabled third, 8 px right of the second
    QCOMPARE(view.read(h.app).clicks[1], 2);
    QCOMPARE(view.read(h.app).clicks[2], 0);
    h.tw.simulateClick({65, 50}); // halfway: the topmost (the one drawn later)
    QCOMPARE(view.read(h.app).clicks[1], 3);
}

// What blocks the mouse over the gap (an overlay) is not grown through.
void TestAtramentUi::growingStopsAtWhatBlocks()
{
    Harness h({200, 100});
    h.platform->setMinimumHitSize(48);
    Entity<SmallButtons> view = h.app.newEntity<SmallButtons>();
    view.update(h.app, [](SmallButtons &v, Context<SmallButtons> &) { v.overlay = true; });
    h.open(view);
    h.tw.simulateClick({50, 68}); // on the overlay, 2 px above the fourth (the one drawn just before it)
    QCOMPARE(view.read(h.app).clicks[0], 0);
    QCOMPARE(view.read(h.app).clicks[3], 0);
    h.tw.simulateClick({50, 72}); // on the fourth itself
    QCOMPARE(view.read(h.app).clicks[3], 1);
}

// No minimum (the desktop's): only the drawn box takes a press.
void TestAtramentUi::growingOnlyWherePlatformAsks()
{
    Harness h({200, 100});
    Entity<SmallButtons> view = h.app.newEntity<SmallButtons>();
    h.open(view);
    h.tw.simulateClick({50, 30});
    QCOMPARE(view.read(h.app).clicks[0], 0);
    h.tw.simulateTap({150, 50}); // (a finger where nothing is: the touch path's hits, none grown)
    QCOMPARE(view.read(h.app).clicks, (std::vector<int>{0, 0, 0, 0}));
    h.tw.simulateClick({50, 50});
    QCOMPARE(view.read(h.app).clicks[0], 1);
}

// A screen reader's box of a small button is its grown one (TalkBack's focus and its tap), centred
// on the drawn box.
void TestAtramentUi::grownTargetsForScreenReaders()
{
    Harness h({200, 100});
    h.platform->setMinimumHitSize(48);
    Entity<SmallButtons> view = h.app.newEntity<SmallButtons>();
    Window &w = h.open(view);
    w.setAccessibilityEnabled(true);
    h.tw.settle();
    const AccessibilityNode *a = nullptr;
    for (const AccessibilityNode *n : w.accessibilityTree().nodes())
        if (n->role == Role::Button && n->name == u"a")
            a = n;
    QVERIFY(a);
    QCOMPARE(a->bounds.width(), 48.0f);
    QCOMPARE(a->bounds.height(), 48.0f);
    QCOMPARE(a->bounds.center().x, 50.0f);
    QCOMPARE(a->bounds.center().y, 50.0f);
}

// A drag over the window: the element under it says what a drop would do from the offer's MIME
// types alone (no data yet); none where nothing takes it; after it leaves, nothing.
void TestAtramentUi::dragOverAsksTheElementUnderIt()
{
    Harness h({200, 100});
    Entity<DropTargets> view = h.app.newEntity<DropTargets>();
    h.open(view);
    const DragOffer files{{"text/uri-list"}, dropActions({DropAction::Copy, DropAction::Move})};
    QCOMPARE(h.tw.simulateDragEnter({50, 25}, files), DropAction::Copy);
    QCOMPARE(h.tw.simulateDragMove({150, 25}), DropAction::None); // the text target takes no files
    QCOMPARE(h.tw.simulateDragMove({50, 80}), DropAction::None);  // nothing to drop on
    QCOMPARE(h.tw.simulateDragMove({40, 20}), DropAction::Copy);
    h.tw.simulateDragLeave();
    QCOMPARE(h.tw.simulateDragMove({40, 20}), DropAction::None);
    QCOMPARE(h.tw.simulateDragEnter({150, 25}, DragOffer{{"text/plain"}, dropActions({DropAction::Move})}),
             DropAction::Move);
}

// The drop: the data, read only now, to the element under it, which says whether it took it.
void TestAtramentUi::dropGivesTheData()
{
    Harness h({200, 100});
    Entity<DropTargets> view = h.app.newEntity<DropTargets>();
    h.open(view);
    h.tw.simulateDragEnter({50, 25}, DragOffer{{"text/uri-list"}, dropActions({DropAction::Copy})});
    QVERIFY(h.tw.simulateDrop({50, 25}, DragData{{}, {"/home/ja/Notatki/łąka.md"}}, DropAction::Copy));
    QCOMPARE(view.read(h.app).files, std::vector<std::string>{"/home/ja/Notatki/łąka.md"});
    h.tw.simulateDragEnter({150, 25}, DragOffer{{"text/plain"}, dropActions({DropAction::Move})});
    QVERIFY(h.tw.simulateDrop({150, 25}, DragData{{{"text/plain", u"gęś"}}, {}}, DropAction::Move));
    QCOMPARE(view.read(h.app).text, std::u16string(u"gęś (move)"));
    h.tw.simulateDragEnter({50, 80}, DragOffer{{"text/plain"}, dropActions({DropAction::Copy})});
    QVERIFY(!h.tw.simulateDrop({50, 80}, DragData{{{"text/plain", u"nic"}}, {}}, DropAction::Copy));
    // A target that only shows the drag over it takes no drop; after a drop the offer is gone.
    QCOMPARE(h.tw.simulateDragEnter({170, 75}, DragOffer{{"text/plain"}, dropActions({DropAction::Link})}),
             DropAction::Link);
    QVERIFY(!h.tw.simulateDrop({170, 75}, DragData{{{"text/plain", u"nic"}}, {}}, DropAction::Link));
    QCOMPARE(h.tw.simulateDragMove({170, 75}), DropAction::None);
}

// A press on a draggable element moved past the platform's slop starts the platform's drag of its
// data, once; a smaller move starts none.
void TestAtramentUi::draggableStartsPastTheSlop()
{
    Harness h({200, 100});
    Entity<DropTargets> view = h.app.newEntity<DropTargets>();
    h.open(view);
    h.tw.simulateMouseMove({20, 75});
    h.tw.simulateMouseDown({20, 75});
    h.tw.simulateMouseMove({21, 76}, MouseButton::Left);
    h.tw.simulateMouseMove({28, 75}, MouseButton::Left); // the slop itself (8 px): not past it
    QCOMPARE(int(h.tw.startedDrags().size()), 0);
    // Released there, then a press elsewhere dragged: not the note's.
    h.tw.simulateMouseUp({28, 75});
    h.tw.simulateMouseDown({150, 25});
    h.tw.simulateMouseMove({150, 60}, MouseButton::Left);
    h.tw.simulateMouseUp({150, 60});
    QCOMPARE(int(h.tw.startedDrags().size()), 0);
    // A press on the note's button (it keeps its press) drags nothing.
    h.tw.simulateMouseDown({90, 75});
    h.tw.simulateMouseMove({90, 95}, MouseButton::Left);
    h.tw.simulateMouseUp({90, 95});
    QCOMPARE(int(h.tw.startedDrags().size()), 0);
    h.tw.simulateMouseDown({20, 75});
    h.tw.simulateMouseMove({40, 75}, MouseButton::Left);
    h.tw.simulateMouseMove({60, 75}, MouseButton::Left);
    QCOMPARE(int(h.tw.startedDrags().size()), 1);
    QCOMPARE(h.tw.startedDrags().front().texts.front().second, std::u16string(u"zażółć"));
    h.tw.simulateMouseUp({60, 75});
    // The drop's end told to the source once: a Move (its original goes).
    h.tw.simulateDragEnded(DropAction::Move);
    h.tw.simulateDragEnded(DropAction::Copy);
    QCOMPARE(view.read(h.app).ended, std::vector<DropAction>{DropAction::Move});
    // A press elsewhere drags nothing.
    h.tw.simulateMouseDown({150, 25});
    h.tw.simulateMouseMove({180, 25}, MouseButton::Left);
    QCOMPARE(int(h.tw.startedDrags().size()), 1);
    // Where the platform has no drag and drop, nothing waits for an end.
    h.tw.setDragAndDrop(false);
    h.tw.simulateMouseUp({180, 25});
    h.tw.simulateMouseDown({20, 75});
    h.tw.simulateMouseMove({60, 75}, MouseButton::Left);
    QCOMPARE(int(h.tw.startedDrags().size()), 2);
    h.tw.simulateDragEnded(DropAction::Copy);
    QCOMPARE(view.read(h.app).ended, std::vector<DropAction>{DropAction::Move});
}

// Elements that take no input get no hitbox (the hit test walks only what can answer).
void TestAtramentUi::hitboxesOnlyWhereInputIsTaken()
{
    struct Plain {
        AnyElement render(Window &, Context<Plain> &cx)
        {
            Div root = div().sizeFull();
            for (int i = 0; i < 5; ++i)
                std::move(root).child(div().w(10).h(10).bg(kRed));
            return std::move(root).child(div().w(10).h(10).onClick(
                    cx.listener([](Plain &, const ClickEvent &, Window &, Context<Plain> &) { })));
        }
    };
    Harness h;
    Entity<Plain> view = h.app.newEntity<Plain>();
    Window &w = h.open(view);
    QCOMPARE(w.lastFrameStats().hitboxes, std::size_t(1));
}

void TestAtramentUi::keySequences()
{
    Harness h;
    h.app.keymap().bind(u"ctrl-k ctrl-s", u"workspace::save");
    Entity<Keys> keys = h.app.newEntity<Keys>();
    h.open(keys);
    h.tw.simulateClick({ 20, 20 });
    auto actions = [&] {
        std::vector<std::u16string> out;
        for (const auto &e : keys.read(h.app).log) {
            if (e.rfind(u"key:", 0) != 0)
                out.push_back(e);
        }
        return out;
    };
    h.tw.simulateKeystrokes(u"ctrl-k");
    QVERIFY(actions().empty());
    h.tw.simulateKeystrokes(u"ctrl-s");
    QCOMPARE(actions(), (std::vector<std::u16string> { u"save" }));
    // A broken-off sequence: ctrl-k then x — x is handled on its own.
    h.tw.simulateKeystrokes(u"ctrl-k x ctrl-k ctrl-s");
    QCOMPARE(actions(), (std::vector<std::u16string> { u"save", u"save" }));
}

void TestAtramentUi::siblingsKeepTheirKeys_data()
{
    QTest::addColumn<SiblingListens>("listens");
    QTest::newRow("key down") << SiblingListens::KeyDown;
    QTest::newRow("key up") << SiblingListens::KeyUp;
    QTest::newRow("capture") << SiblingListens::CaptureKeyDown;
    QTest::newRow("action") << SiblingListens::Action;
}

void TestAtramentUi::siblingsKeepTheirKeys()
{
    QFETCH(SiblingListens, listens);
    Harness h;
    h.app.keymap().bind(u"ctrl-n", u"lista::nowa");
    Entity<Siblings> view = h.app.newEntity<Siblings>(listens);
    Window &w = h.open(view);
    view.read(h.app).focus.focus(w);
    h.tw.settle();
    h.tw.simulateKeystrokes(u"x ctrl-n");
    QCOMPARE(view.read(h.app).focusedHeard, 2);
    QCOMPARE(view.read(h.app).heard, 0);
}

// App::addFonts: a font that may change a text asks every window for a frame, which lays its text out
// with the font; the same font again, or bytes that are no font, ask for none.
void TestAtramentUi::fontsAddedDrawTheNextFrame()
{
    auto fonts = std::make_shared<FontCollection>();
    fonts->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
    fonts->setFallbackFamilies({u"Brulion Emoji"});
    auto platform = std::make_shared<TestPlatform>();
    App app(platform, fonts);
    TestWindow &tw = platform->newWindow({200, 40}, 1);
    TestWindow &other = platform->newWindow({200, 40}, 1);
    Entity<Greeting> greeting = app.newEntity<Greeting>();
    app.openWindow(tw, greeting);
    app.openWindow(other, app.newEntity<Greeting>());
    tw.settle();
    other.settle();
    const TextLayoutHandle &handle = greeting.read(app).handle;
    QVERIFY(handle.layout());
    QCOMPARE(handle.layout()->glyphs().back().glyph, 0u); // Inter's .notdef
    const std::uint64_t generation = fonts->generation();

    const auto emoji = fontBytes("BrulionEmoji.ttf");
    QVERIFY(emoji);
    app.addFonts({emoji});
    QCOMPARE(fonts->generation(), generation + 1);
    QVERIFY(tw.frameRequested());
    QVERIFY(other.frameRequested());
    QCOMPARE(tw.settle(), 1);
    QCOMPARE(other.settle(), 1);
    QCOMPARE(fonts->faceInfo(handle.layout()->glyphs().back().face).family, std::u16string(u"Brulion Emoji"));
    QVERIFY(handle.layout()->glyphs().back().glyph != 0);

    app.addFonts({emoji, FontFile{BRULION_SOURCE_DIR "/assets/fonts/BrulionEmoji.ttf"}});
    app.addFonts({std::make_shared<const std::vector<std::uint8_t>>(64, 0)});
    app.addFonts({});
    QCOMPARE(fonts->generation(), generation + 1);
    QVERIFY(!tw.frameRequested());
    QVERIFY(!other.frameRequested());
}

void TestAtramentUi::contextAroundTheFocus()
{
    Harness h;
    h.app.keymap().bind(u"ctrl-n", u"lista::nowa", u"Lista");
    Entity<ContextAround> view = h.app.newEntity<ContextAround>();
    Window &w = h.open(view);
    view.read(h.app).inside.focus(w);
    h.tw.settle();
    h.tw.simulateKeystrokes(u"ctrl-n");
    QCOMPARE(view.read(h.app).added, 1);
    view.read(h.app).outside.focus(w);
    h.tw.settle();
    h.tw.simulateKeystrokes(u"ctrl-n");
    QCOMPARE(view.read(h.app).added, 1);
}

void TestAtramentUi::opacityFadesItsBoxOnly()
{
    Harness h;
    h.open(h.app.newEntity<Faded>());
    const Pixel faded = h.tw.pixel(20, 20);
    QVERIFY2(faded.r > 240 && faded.g > 110 && faded.g < 145 && faded.b > 110 && faded.b < 145,
             describe(faded).constData());
    QVERIFY2(near(h.tw.pixel(60, 20), kBlue), describe(h.tw.pixel(60, 20)).constData());
}

void TestAtramentUi::captureSeesKeysFirst()
{
    Harness h;
    Entity<Capture> capture = h.app.newEntity<Capture>();
    h.open(capture);
    h.tw.simulateClick({ 20, 20 });
    h.tw.simulateKeystrokes(u"x enter");
    // x: seen on the way down, then the field's, then bubbling out; Enter: stopped on the way down.
    const std::vector<std::u16string> expected { u"capture:x", u"field:x", u"outer:x", u"capture:enter" };
    QCOMPARE(capture.read(h.app).log, expected);
}

void TestAtramentUi::inputHandlerTyping()
{
    Harness h;
    Entity<Field> field = h.app.newEntity<Field>();
    Window &w = h.open(field);
    QVERIFY(!h.tw.inputHandler());
    h.tw.simulateClick({ 10, 10 });
    QVERIFY(field.read(h.app).focus.isFocused(w));
    QVERIFY(h.tw.inputHandler());
    h.tw.simulateTyping(u"żółw");
    QCOMPARE(field.read(h.app).text, std::u16string(u"żółw"));
    // Composition: marked text replaced as the input method changes its mind, then committed.
    h.tw.simulateComposition(u"ą");
    QCOMPARE(field.read(h.app).text, std::u16string(u"żółwą"));
    QVERIFY(field.read(h.app).marked.has_value());
    h.tw.simulateComposition(u"ąb");
    QCOMPARE(field.read(h.app).text, std::u16string(u"żółwąb"));
    h.tw.simulateCommit(u"ę");
    QCOMPARE(field.read(h.app).text, std::u16string(u"żółwę"));
    QVERIFY(!field.read(h.app).marked);
    // Ctrl+letter is not text.
    h.tw.simulateKeystrokes(u"ctrl-a");
    QCOMPARE(field.read(h.app).text, std::u16string(u"żółwę"));
    QVERIFY(h.tw.inputStateChanges() > 0);
}

void TestAtramentUi::wheelScrolls()
{
    Harness h({ 100, 100 });
    h.open(h.app.newEntity<Scroller>());
    // Rows of 50: blue, red, blue, …
    QVERIFY(near(h.tw.pixel(50, 10), kBlue));
    QVERIFY(near(h.tw.pixel(50, 60), kRed));
    h.tw.simulateScroll({ 50, 50 }, { 0, 50 });
    QVERIFY2(near(h.tw.pixel(50, 10), kRed), describe(h.tw.pixel(50, 10)).constData());
    // Clamped at the end: 20 rows of 50 = 1000, viewport 100 → at most 900.
    h.tw.simulateScroll({ 50, 50 }, { 0, 100000 });
    QVERIFY(near(h.tw.pixel(50, 10), kBlue)); // row 18
    QVERIFY(near(h.tw.pixel(50, 60), kRed)); // row 19
    h.tw.simulateScroll({ 50, 50 }, { 0, -100000 });
    QVERIFY(near(h.tw.pixel(50, 10), kBlue));
}

void TestAtramentUi::uniformListIsVirtual()
{
    Harness h({ 100, 200 });
    Entity<BigList> list = h.app.newEntity<BigList>();
    h.open(list);
    // 200 px of 20 px rows: about 11 rows rendered, not 100 000.
    const int first = list.read(h.app).rendered;
    QVERIFY2(first > 0 && first <= 12, qPrintable(QString::number(first)));
    QVERIFY(near(h.tw.pixel(50, 5), kGreen)); // row 0
    QVERIFY(near(h.tw.pixel(50, 25), kRed)); // row 1
    h.tw.simulateScroll({ 50, 50 }, { 0, 20 * 50000 });
    QVERIFY(near(h.tw.pixel(50, 5), kGreen)); // row 50 000
    QVERIFY(list.read(h.app).rendered - first <= 24);
    h.tw.simulateScroll({ 50, 50 }, { 0, 20 * 1e6f });
    QVERIFY(near(h.tw.pixel(50, 195), kRed)); // the last row, 99 999
}

void TestAtramentUi::textWrapsInNarrowColumn()
{
    Harness h({ 400, 200 });
    Entity<Labels> labels = h.app.newEntity<Labels>();
    Window &w = h.open(labels);
    auto inkRows = [&] {
        int rows = 0;
        for (int y = 0; y < 200; ++y) {
            bool ink = false;
            for (int x = 0; x < 400 && !ink; ++x)
                ink = h.tw.pixel(x, y).r < 128;
            rows += ink ? 1 : 0;
        }
        return rows;
    };
    const int wide = inkRows();
    QVERIFY2(wide > 8 && wide < 30, qPrintable(QString::number(wide))); // one line of 16 px text
    labels.update(h.app, [](Labels &l, Context<Labels> &cx) {
        l.width = 60;
        cx.notify();
    });
    h.tw.settle();
    const int narrow = inkRows();
    QVERIFY2(narrow > wide * 2, qPrintable(QString::number(narrow))); // three lines
    QVERIFY(w.lastFrameStats().primitives > 10); // glyphs
}

void TestAtramentUi::scaleFactorDoublesPixels()
{
    Harness h({ 200, 50 }, 2);
    h.open(h.app.newEntity<Row>());
    QCOMPARE(h.tw.image().width, 400);
    QVERIFY(near(h.tw.pixel(25, 50), kRed));
    QVERIFY(near(h.tw.pixel(85, 50), white()));
    QVERIFY(near(h.tw.pixel(105, 50), kGreen));
    // Moved to a screen of another density: a frame at once, in its pixels.
    h.tw.setScaleFactor(1);
    QCOMPARE(h.tw.image().width, 200);
    QVERIFY(near(h.tw.pixel(25, 25), kRed));
    QVERIFY(near(h.tw.pixel(52, 25), kGreen));
}

void TestAtramentUi::elementStateFollowsElement()
{
    Harness h;
    Entity<Stateful> view = h.app.newEntity<Stateful>();
    h.open(view);
    h.tw.simulateMouseMove({ 20, 20 });
    QVERIFY(near(h.tw.pixel(20, 20), kGreen));
    // The element goes for a frame: its hover state goes with it, and it comes back unhovered.
    view.update(h.app, [](Stateful &s, Context<Stateful> &cx) {
        s.show = false;
        cx.notify();
    });
    h.tw.settle();
    h.tw.simulateMouseMove({ 150, 80 });
    view.update(h.app, [](Stateful &s, Context<Stateful> &cx) {
        s.show = true;
        cx.notify();
    });
    h.tw.settle();
    QVERIFY(near(h.tw.pixel(20, 20), kRed));
}

void TestAtramentUi::steadyFrameAllocatesNothingNew()
{
    Harness h({ 400, 200 });
    Entity<Labels> labels = h.app.newEntity<Labels>();
    Window &w = h.open(labels);
    for (int i = 0; i < 3; ++i) {
        w.refresh();
        h.tw.settle();
    }
    const std::size_t bytes = w.lastFrameStats().arenaBytes;
    QVERIFY(bytes > 0);
    for (int i = 0; i < 5; ++i) {
        w.refresh();
        h.tw.settle();
        QCOMPARE(w.lastFrameStats().arenaBytes, bytes);
    }
}

void TestAtramentUi::imageFit()
{
    const Rect box = Rect::fromXYWH(0, 0, 100, 50);
    QCOMPARE(Img::fitRect({ 200, 200 }, box, ObjectFit::Contain), Rect::fromXYWH(25, 0, 50, 50));
    QCOMPARE(Img::fitRect({ 200, 200 }, box, ObjectFit::Cover), Rect::fromXYWH(0, -25, 100, 100));
    QCOMPARE(Img::fitRect({ 20, 10 }, box, ObjectFit::ScaleDown), Rect::fromXYWH(40, 20, 20, 10));
    QCOMPARE(Img::fitRect({ 20, 10 }, box, ObjectFit::Fill), box);
}

void TestAtramentUi::appearanceDrawsAFrame()
{
    // A platform that says nothing: light, motion, normal contrast, the text at its size.
    QCOMPARE(Appearance{}, (Appearance{false, false, false, 1}));
    Harness h({100, 100});
    Entity<Looks> looks = h.app.newEntity<Looks>();
    Window &w = h.open(looks);
    QCOMPARE(w.appearance(), Appearance{});
    QVERIFY(near(h.tw.pixel(50, 50), white()));
    // The system goes dark (night mode, with large text and animations off): a frame at once, the
    // view sees all of it.
    const int frames = h.tw.framesPresented();
    const Appearance night{true, true, true, 1.3f};
    h.tw.setAppearance(night);
    QCOMPARE(h.tw.framesPresented(), frames + 1);
    QCOMPARE(w.appearance(), night);
    QCOMPARE(looks.read(h.app).seen, night);
    QVERIFY(near(h.tw.pixel(50, 50), black()));
    // Each field on its own.
    QVERIFY(!(night == Appearance{false, true, true, 1.3f}));
    QVERIFY(!(night == Appearance{true, false, true, 1.3f}));
    QVERIFY(!(night == Appearance{true, true, false, 1.3f}));
    QVERIFY(!(night == Appearance{true, true, true, 1}));
    h.tw.setAppearance({});
    QCOMPARE(looks.read(h.app).seen, Appearance{});
    QVERIFY(near(h.tw.pixel(50, 50), white()));
    // A window opened on a dark system is dark from its first frame.
    Harness dark({100, 100});
    dark.tw.setAppearance(night);
    Window &opened = dark.open(dark.app.newEntity<Looks>());
    QCOMPARE(opened.appearance(), night);
    QVERIFY(near(dark.tw.pixel(50, 50), black()));
}

void TestAtramentUi::safeAreaReachesViews()
{
    Harness h({100, 200});
    Entity<Looks> looks = h.app.newEntity<Looks>();
    Window &w = h.open(looks);
    QCOMPARE(w.safeArea(), Edges{});
    QVERIFY(near(h.tw.pixel(50, 5), kRed));
    QVERIFY(near(h.tw.pixel(50, 195), white()));
    // The status bar's 24 px and the navigation bar's 16 below: told as a resize, a frame at once.
    const int frames = h.tw.framesPresented();
    const Edges bars{24, 0, 16, 0};
    h.tw.setSafeArea(bars);
    QCOMPARE(h.tw.framesPresented(), frames + 1);
    QCOMPARE(w.safeArea(), bars);
    QCOMPARE(looks.read(h.app).insets, bars);
    QVERIFY(near(h.tw.pixel(50, 5), white())); // the background under the status bar
    QVERIFY(near(h.tw.pixel(50, 30), kRed));   // the bar below it
    QVERIFY(near(h.tw.pixel(50, 190), kBlue)); // the pad over the navigation bar
    QVERIFY(near(h.tw.pixel(50, 180), white()));
    h.tw.setSafeArea({});
    QCOMPARE(w.safeArea(), Edges{});
    QVERIFY(near(h.tw.pixel(50, 5), kRed));
    // A window opened under the bars is padded from its first frame.
    Harness phone({100, 200});
    phone.tw.setSafeArea(bars);
    Window &opened = phone.open(phone.app.newEntity<Looks>());
    QCOMPARE(opened.safeArea(), bars);
    QVERIFY(near(phone.tw.pixel(50, 30), kRed));
}

void TestAtramentUi::shareGoesToThePlatform()
{
    Harness h;
    QVERIFY(!h.platform->lastShare());
    // The test platform has a share sheet: the request reaches it as it was made.
    ShareRequest note;
    note.title = u"Udostępnij notatkę";
    note.text = u"Zażółć gęślą jaźń";
    note.files = {"/notatki/dziennik/2026-11-30.md"};
    note.mimeType = u"text/markdown";
    QVERIFY(h.app.share(note));
    QVERIFY(h.platform->lastShare());
    QCOMPARE(QString::fromStdU16String(h.platform->lastShare()->title), QStringLiteral("Udostępnij notatkę"));
    QCOMPARE(QString::fromStdU16String(h.platform->lastShare()->text), QStringLiteral("Zażółć gęślą jaźń"));
    QCOMPARE(h.platform->lastShare()->files, std::vector<std::string>{"/notatki/dziennik/2026-11-30.md"});
    QCOMPARE(QString::fromStdU16String(h.platform->lastShare()->mimeType), QStringLiteral("text/markdown"));
    // One without a sheet says so (the caller copies instead); the request is still recorded.
    h.platform->setShareSheet(false);
    ShareRequest link;
    link.text = u"https://example.org/ą";
    QVERIFY(!h.app.share(link));
    QCOMPARE(QString::fromStdU16String(h.platform->lastShare()->text), QStringLiteral("https://example.org/ą"));
    QVERIFY(h.platform->lastShare()->files.empty());
}

void TestAtramentUi::platformDefaultsChangeNothing()
{
    // A platform and a window that override none of the additions: no share sheet, Android's fling
    // limits, the default appearance, no safe area.
    struct Bare final : Platform {
        std::unique_ptr<PlatformWindow> openWindow(const WindowOptions &) override { return nullptr; }
        void post(std::function<void()>) override { }
        TimerId postDelayed(std::chrono::milliseconds, std::function<void()>) override { return 0; }
        void cancel(TimerId) override { }
        std::chrono::steady_clock::time_point now() const override { return {}; }
        void writeClipboard(std::u16string_view) override { }
        std::optional<std::u16string> readClipboard() override { return std::nullopt; }
    } bare;
    QVERIFY(!bare.share(ShareRequest{u"Udostępnij", u"ż", {}, {}}));
    QCOMPARE(bare.flingLimits().minVelocity, 50.0f);
    QCOMPARE(bare.flingLimits().maxVelocity, 8000.0f);
    struct BareWindow final : PlatformWindow {
        Size contentSize() const override { return {10, 10}; }
        float scaleFactor() const override { return 1; }
        Point mousePosition() const override { return {}; }
        Modifiers modifiers() const override { return {}; }
        bool isActive() const override { return true; }
        void requestFrame() override { }
        void present(const Scene &, Atlas &) override { }
        void setCursor(CursorStyle) override { }
    } window;
    QCOMPARE(window.appearance(), Appearance{});
    QCOMPARE(window.safeArea(), Edges{});
}

// The pixels a frame changes on the one presented before (Scene::damage, for a platform that draws
// only those): none for the first frame and after a resize or a new scale, a box's when only it
// changed (in device pixels), nothing when nothing did.
namespace {
struct TwoBoxes {
    bool lit = false;
    explicit TwoBoxes(Context<TwoBoxes> &) { }
    AnyElement render(Window &, Context<TwoBoxes> &)
    {
        return div()
                .sizeFull()
                .bg(rgb(0xffffff))
                .child(div().absolute().left(10).top(10).size(20).bg(rgb(0x00ff00)))
                .child(div().absolute()
                               .left(50)
                               .top(10)
                               .size(20)
                               .bg(lit ? rgb(0xff0000) : rgb(0x0000ff))
                               .when(lit, [](Div &&d) { return std::move(d).cursorPointer().ariaLabel(u"lit"); }));
    }
};
} // namespace

void TestAtramentUi::damageOfAFrame()
{
    Harness h({100, 50}, 2);
    Entity<TwoBoxes> boxes = h.app.newEntity<TwoBoxes>();
    h.app.openWindow(h.tw, boxes);
    h.tw.settle();
    QVERIFY(!h.tw.lastScene()->damage()); // (the first frame: all of it)
    boxes.update(h.app, [](TwoBoxes &b, Context<TwoBoxes> &cx) {
        b.lit = true;
        cx.notify();
    });
    h.tw.settle();
    QCOMPARE(h.tw.lastScene()->damage(), std::optional<Rect>(Rect{{100, 20}, {40, 40}}));
    h.app.windows().front()->refresh();
    h.tw.settle();
    QCOMPARE(h.tw.lastScene()->damage(), std::optional<Rect>(Rect{}));
    h.tw.resize({120, 50});
    h.tw.settle();
    QVERIFY(!h.tw.lastScene()->damage());
    h.tw.setScaleFactor(1);
    h.tw.settle();
    QVERIFY(!h.tw.lastScene()->damage());
    // (The test window's pixels stay the whole frame's.)
    QVERIFY(h.tw.pixel(55, 15) == (Pixel{255, 0, 0, 255}));
}

// The element under a pointer that has not moved changes its cursor in a new frame: the platform's
// cursor follows (each frame's).
void TestAtramentUi::cursorFollowsAFrameUnderAStillPointer()
{
    Harness h({100, 50});
    Entity<TwoBoxes> boxes = h.app.newEntity<TwoBoxes>();
    h.app.openWindow(h.tw, boxes);
    h.tw.settle();
    h.tw.simulateMouseMove({60, 20});
    QCOMPARE(h.tw.cursor(), CursorStyle::Arrow);
    boxes.update(h.app, [](TwoBoxes &b, Context<TwoBoxes> &cx) {
        b.lit = true; // (lit: a pointing hand over it)
        cx.notify();
    });
    h.tw.settle();
    QCOMPARE(h.tw.cursor(), CursorStyle::PointingHand);
}

// A frame asked for while the Window tells the platform of the accessibility tree's changes (a
// bridge answering a screen reader in the call) is not built inside that frame.
void TestAtramentUi::noFrameInsideTheAccessibilityCall()
{
    Harness h({100, 50});
    Entity<TwoBoxes> boxes = h.app.newEntity<TwoBoxes>();
    Window &w = h.app.openWindow(h.tw, boxes);
    w.setAccessibilityEnabled(true);
    h.tw.settle();
    int inside = 0;
    const int before = h.tw.framesPresented();
    h.tw.onAccessibilityChanged = [&] {
        const int frames = h.tw.framesPresented();
        w.draw();
        inside += h.tw.framesPresented() - frames;
    };
    boxes.update(h.app, [](TwoBoxes &b, Context<TwoBoxes> &cx) {
        b.lit = true;
        cx.notify();
    });
    h.tw.settle();
    h.tw.onAccessibilityChanged = {};
    QVERIFY(h.tw.framesPresented() > before);
    QCOMPARE(inside, 0);
}

// A pinch (two fingers, a touchpad's) goes to the elements under its center, innermost first, as a
// wheel does: each step's scale relative to the one before, its phase; one stopping it keeps it
// from those around it; outside them nobody hears it.
namespace {
struct Pinched {
    QList<float> inner, outer;
    QList<TouchPhase> phases;
    bool stop = false;
    explicit Pinched(Context<Pinched> &) { }
    AnyElement render(Window &, Context<Pinched> &cx)
    {
        const EntityId id = cx.entityId();
        return div().sizeFull().child(
                div().absolute()
                        .left(10)
                        .top(10)
                        .size(60)
                        .onPinch([id](const PinchEvent &e, Window &, App &a) {
                            a.updateEntity<Pinched>(id,
                                                    [&e](Pinched &p, Context<Pinched> &) { p.outer.append(e.scale); });
                        })
                        .child(div().absolute().left(10).top(10).size(20).onPinch(
                                [id](const PinchEvent &e, Window &w, App &a) {
                                    a.updateEntity<Pinched>(id, [&](Pinched &p, Context<Pinched> &) {
                                        p.inner.append(e.scale);
                                        p.phases.append(e.phase);
                                        if (p.stop)
                                            w.stopPropagation();
                                    });
                                })));
    }
};
} // namespace

void TestAtramentUi::pinchToTheElementUnderItsCenter()
{
    Harness h({100, 100});
    Entity<Pinched> view = h.app.newEntity<Pinched>();
    h.open(view);
    h.tw.simulatePinch({30, 30}, 1.0f, TouchPhase::Started);
    h.tw.simulatePinch({30, 30}, 1.25f, TouchPhase::Moved);
    h.tw.simulatePinch({30, 30}, 1.0f, TouchPhase::Ended);
    QCOMPARE(view.read(h.app).inner, (QList<float>{1.0f, 1.25f, 1.0f}));
    QCOMPARE(view.read(h.app).phases, (QList<TouchPhase>{TouchPhase::Started, TouchPhase::Moved, TouchPhase::Ended}));
    QCOMPARE(view.read(h.app).outer, (QList<float>{1.0f, 1.25f, 1.0f}));
    // Over the outer box only.
    h.tw.simulatePinch({60, 60}, 0.5f, TouchPhase::Moved);
    QCOMPARE(view.read(h.app).inner.size(), 3);
    QCOMPARE(view.read(h.app).outer.last(), 0.5f);
    // Stopped by the inner one: the outer hears nothing.
    view.update(h.app, [](Pinched &p, Context<Pinched> &) { p.stop = true; });
    h.tw.simulatePinch({30, 30}, 2.0f, TouchPhase::Moved);
    QCOMPARE(view.read(h.app).inner.last(), 2.0f);
    QCOMPARE(view.read(h.app).outer.last(), 0.5f);
    // Outside both: nobody.
    h.tw.simulatePinch({90, 90}, 3.0f, TouchPhase::Moved);
    QCOMPARE(view.read(h.app).outer.last(), 0.5f);
}

// Two fingers' pinch leaves no hover where it ended (a finger is over nothing, as after a tap); a
// touchpad's leaves it under the pointer, which is there.
namespace {
struct HoverBox {
    explicit HoverBox(Context<HoverBox> &) { }
    AnyElement render(Window &, Context<HoverBox> &)
    {
        return div()
                .sizeFull()
                .bg(rgb(0xffffff))
                .child(div().absolute()
                               .left(10)
                               .top(10)
                               .size(40)
                               .bg(rgb(0x0000ff))
                               .hover([](Style &st) { st.background = Background::solid(rgb(0xff0000)); })
                               .onPinch([](const PinchEvent &, Window &, App &) {}));
    }
};
} // namespace

void TestAtramentUi::fingersPinchingLeaveNoHover()
{
    Harness h({100, 100});
    Entity<HoverBox> view = h.app.newEntity<HoverBox>();
    h.open(view);
    h.tw.simulatePinch({30, 30}, 1.0f, TouchPhase::Started);
    h.tw.simulatePinch({30, 30}, 1.5f, TouchPhase::Moved);
    h.tw.simulatePinch({30, 30}, 1.0f, TouchPhase::Ended);
    h.tw.settle();
    QVERIFY(h.tw.pixel(30, 30) == (Pixel{0, 0, 255, 255}));
    h.tw.simulatePinch({30, 30}, 1.5f, TouchPhase::Moved, {}, PointerKind::Mouse); // (a touchpad's)
    h.tw.settle();
    QVERIFY(h.tw.pixel(30, 30) == (Pixel{255, 0, 0, 255}));
}

// A wheel is the window's only when something used it — a container scrolled, a listener stopped
// it —, not because a hitbox is under the pointer: one nobody used goes on to what holds the window
// (the page around an embedded view scrolls). The same for a pinch.
namespace {
struct WheelPlaces {
    ScrollHandle scroll;
    bool stop = false;
    explicit WheelPlaces(Context<WheelPlaces> &) { }
    AnyElement render(Window &, Context<WheelPlaces> &)
    {
        const WheelPlaces *self = this;
        Div list = div().absolute().left(0).top(0).w(50).h(50).flexCol().overflowYScroll().trackScroll(scroll);
        for (int i = 0; i < 10; ++i)
            std::move(list).child(div().h(20).flexShrink0().bg(i % 2 ? rgb(0xeeeeee) : rgb(0xdddddd)));
        return div()
                .sizeFull()
                .child(std::move(list))
                .child(div().absolute().left(60).top(0).size(30).cursorPointer().onClick(
                        [](const ClickEvent &, Window &, App &) {}))
                .child(div().absolute().left(60).top(40).size(30).onScrollWheel(
                        [self](const ScrollWheelEvent &, Window &w, App &) {
                            if (self->stop)
                                w.stopPropagation();
                        }));
    }
};
} // namespace

void TestAtramentUi::wheelTakenOnlyWhenUsed()
{
    Harness h({100, 100});
    Entity<WheelPlaces> view = h.app.newEntity<WheelPlaces>();
    h.open(view);
    // Over a button (a hitbox) that does nothing with it: not taken.
    QVERIFY(!h.tw.simulateScroll({75, 15}, {0, 40}));
    // Over a list that scrolls: taken; at its end, not (the page around it may scroll on).
    const bool taken = h.tw.simulateScroll({25, 25}, {0, 1000});
    QCOMPARE(view.read(h.app).scroll.offset().y, 150.0f);
    QVERIFY(taken);
    QVERIFY(!h.tw.simulateScroll({25, 25}, {0, 40}));
    // A listener's: taken when it stops it.
    QVERIFY(!h.tw.simulateScroll({75, 55}, {0, 40}));
    view.update(h.app, [](WheelPlaces &v, Context<WheelPlaces> &) { v.stop = true; });
    QVERIFY(h.tw.simulateScroll({75, 55}, {0, 40}));
    // A pinch nobody stopped: not taken either.
    QVERIFY(!h.tw.simulatePinch({75, 15}, 1.5f, TouchPhase::Moved));
    // A press over the button stays the window's (only a wheel and a pinch need a user).
    QVERIFY(h.tw.simulateMouseDown({75, 15}));
}

// A press is the window's where something takes presses — a click's element, a field, a scroll
// container —; over an element that only follows the pointer (a hover, a cursor) it is not, and
// goes on to what holds the window (a toast's body leaves the list under it clickable, as BToast's).
namespace {
struct PressPlaces {
    explicit PressPlaces(Context<PressPlaces> &) { }
    AnyElement render(Window &, Context<PressPlaces> &)
    {
        return div()
                .sizeFull()
                .child(div().absolute().left(0).top(0).size(30).onHover([](bool, Window &, App &) { }))
                .child(div().absolute().left(40).top(0).size(30).cursorPointer())
                .child(div().absolute().left(0).top(40).size(30).onClick([](const ClickEvent &, Window &, App &) { }))
                .child(div().absolute().left(40).top(40).size(30).onMouseDown(
                        MouseButton::Left, [](const MouseDownEvent &, Window &, App &) { }));
    }
};
} // namespace

void TestAtramentUi::pressTakenOnlyWhereSomethingTakesIt()
{
    Harness h({100, 100});
    Entity<PressPlaces> view = h.app.newEntity<PressPlaces>();
    h.open(view);
    QVERIFY(!h.tw.simulateMouseDown({15, 15})); // (a hover only)
    h.tw.simulateMouseUp({15, 15});
    QVERIFY(!h.tw.simulateMouseDown({55, 15})); // (a cursor only)
    h.tw.simulateMouseUp({55, 15});
    QVERIFY(h.tw.simulateMouseDown({15, 55}));
    h.tw.simulateMouseUp({15, 55});
    QVERIFY(h.tw.simulateMouseDown({55, 55}));
    h.tw.simulateMouseUp({55, 55});
    QVERIFY(!h.tw.simulateMouseDown({90, 90})); // (nothing)
}

QTEST_GUILESS_MAIN(TestAtramentUi)
#include "tst_atrament_ui.moc"
