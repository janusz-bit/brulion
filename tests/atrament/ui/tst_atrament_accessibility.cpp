// Atrament's semantic tree (ui/accessibility.h) on the test platform: what elements say about
// themselves (roles, names from text, states, bounds), ids that stay across frames, actions of an
// assistive technology reaching the elements' listeners, text inputs, list items, scrolling, the
// events between frames, and nothing built while no assistive technology listens.
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QtTest>

#include <memory>
#include <set>
#include <string>

using namespace brulion::atrament;
using namespace Qt::StringLiterals;

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/";
        f->addFontFile(dir + "ui/BrulionInter-Regular.ttf");
        f->addFontFile(dir + "BrulionEmoji.ttf");
        f->setFallbackFamilies({u"Brulion Emoji"});
        return f;
    }();
    return fonts;
}

std::u16string u16(const std::string &ascii)
{
    return std::u16string(ascii.begin(), ascii.end());
}

QString q(std::u16string_view s)
{
    return QString::fromUtf16(s.data(), qsizetype(s.size()));
}

// Inter's regular, bold and italic faces: text attributes read a run's own face.
std::shared_ptr<FontCollection> loadFontsWithBold()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        const std::string dir = BRULION_SOURCE_DIR "/assets/fonts/ui/";
        f->addFontFile(dir + "BrulionInter-Regular.ttf");
        f->addFontFile(dir + "BrulionInter-Bold.ttf");
        f->addFontFile(dir + "BrulionInter-Italic.ttf");
        return f;
    }();
    return fonts;
}

struct Harness {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    std::shared_ptr<FontCollection> fonts;
    App app;
    TestWindow &tw;
    explicit Harness(Size size = {240, 320}, std::shared_ptr<FontCollection> f = loadFonts())
        : fonts(std::move(f)), app(platform, fonts), tw(platform->newWindow(size))
    {
        tw.setRasterize(false); // the tree is what is tested, not pixels
    }
    template<class T>
    Window &open(const Entity<T> &root, bool accessible = true)
    {
        Window &w = app.openWindow(tw, root);
        w.setAccessibilityEnabled(accessible);
        tw.settle();
        return w;
    }
};

const AccessibilityNode *findNode(const AccessibilityTree &tree, Role role, std::u16string_view name = {})
{
    for (const AccessibilityNode *n : tree.nodes()) {
        if (n->role == role && (name.empty() || n->name == name))
            return n;
    }
    return nullptr;
}

int countEvents(const std::vector<TestWindow::RecordedAccessibilityEvent> &events, AccessibilityEvent::Type type,
                AccessNodeId node = 0)
{
    int n = 0;
    for (const auto &e : events)
        n += e.type == type && (node == 0 || e.node == node);
    return n;
}

// --- views

struct Settings {
    std::u16string title = u"Ustawienia";
    int saves = 0;
    bool notifications = false;
    int deletes = 0;
    bool extra = false;
    Entity<TextInput> name;

    explicit Settings(Context<Settings> &cx)
        : name(cx.newEntity<TextInput>(
                  TextInputOptions{u"Twoje imię", false, InputHandler::Purpose::Text, {}, u"Imię"}))
    { }

    AnyElement render(Window &, Context<Settings> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .gap(4)
                .p(8)
                .child(div().role(Role::Heading).ariaLevel(1).child(title))
                .child(extra ? AnyElement(div().id(u"extra")
                                                  .h(20)
                                                  .ariaLabel(u"Więcej opcji")
                                                  .onClick([](const ClickEvent &, Window &, App &) {})
                                                  .child(u"⋯"))
                             : empty())
                .child(div().id(u"save")
                               .h(24)
                               .flexRow()
                               .onClick(cx.listener(
                                       [](Settings &s, const ClickEvent &e, Window &, Context<Settings> &c) {
                                           s.saves += e.fromAccessibility ? 1 : 100;
                                           c.notify();
                                       }))
                               .child(div().ariaHidden().child(u"💾"))
                               .child(u"Zapisz")
                               .child(u"zmiany"))
                .child(div().id(u"notify")
                               .h(24)
                               .checked(notifications)
                               .onClick(
                                       cx.listener([](Settings &s, const ClickEvent &, Window &, Context<Settings> &c) {
                                           s.notifications = !s.notifications;
                                           c.notify();
                                       }))
                               .child(u"Powiadomienia"))
                .child(div().id(u"delete")
                               .h(24)
                               .disabled()
                               .onClick(
                                       cx.listener([](Settings &s, const ClickEvent &, Window &, Context<Settings> &c) {
                                           ++s.deletes;
                                           c.notify();
                                       }))
                               .child(u"Usuń konto"))
                .child(u"Zażółć gęślą jaźń")
                .child(div().h(30).child(name));
    }
};

struct Rows {
    std::size_t selected = 3;
    AnyElement render(Window &, Context<Rows> &cx)
    {
        Rows *self = this;
        App *app = &cx.app();
        const EntityId id = cx.entityId();
        return div().sizeFull().child(
                uniformList(u"rows", 1000,
                            [self, app, id](std::size_t i, Window &, App &) -> AnyElement {
                                return div()
                                        .id(ElementId(u"row", i))
                                        .h(20)
                                        .flexRow()
                                        .selected(self->selected == i)
                                        .onClick([app, id, i](const ClickEvent &, Window &, App &) {
                                            app->updateEntity<Rows>(id, [i](Rows &r, Context<Rows> &c) {
                                                r.selected = i;
                                                c.notify();
                                            });
                                        })
                                        .child(div().ariaHidden().w(10).child(u"•"))
                                        .child(u"Wiersz " + u16(std::to_string(i + 1)));
                            })
                        .itemHeight(20)
                        .wFull()
                        .h(100)
                        .ariaLabel(u"Notatki"));
    }
};

struct Scroller {
    AnyElement render(Window &, Context<Scroller> &)
    {
        ArenaVector<AnyElement> buttons;
        for (std::uint64_t i = 0; i < 10; ++i)
            buttons.push_back(div().id(ElementId(u"b", i))
                                      .h(40)
                                      .flexShrink0()
                                      .onClick([](const ClickEvent &, Window &, App &) { })
                                      .child(u"Przycisk " + u16(std::to_string(i))));
        return div().sizeFull().child(div().id(u"scroller").h(100).flexCol().overflowYScroll().children(buttons));
    }
};

// A status line read out when it changes (a live region), a section shown as a pane with its title,
// and a slider whose value is said in words.
struct Regions {
    Live live = Live::Polite;
    std::u16string status = u"Zapisano 0 razy";
    bool paneShown = true;
    std::u16string pane = u"Dziennik";
    float level = 40;
    std::u16string levelText = u"40 %";

    AnyElement render(Window &, Context<Regions> &)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(8)
                .gap(4)
                .child(div().id(u"status").h(20).ariaLive(live).child(status))
                .child(paneShown ? AnyElement(div().id(u"pane").h(40).paneTitle(pane).child(u"Treść sekcji")) : empty())
                .child(div().id(u"level")
                               .h(20)
                               .role(Role::Slider)
                               .ariaLabel(u"Głośność")
                               .rangeValue(level, 0, 100, 10)
                               .ariaValueText(levelText));
    }
};

// A text field in a frame of 200 × 40 at (8, 8), padded 12 / 9: drawn (a border, a background),
// not drawn (nothing, a border's colour without its width, a width without a colour, a drawn box
// beside the field in it), or drawn around a button before the field.
enum class FieldFrame { None, Border, Background, AfterAButton, BorderColourOnly, BorderWidthOnly, BesideABox };

struct Field {
    FieldFrame frame;
    Entity<TextInput> input;
    float shift = 0; // the frame moved down

    Field(Context<Field> &cx, FieldFrame f, TextInputOptions options)
        : frame(f), input(cx.newEntity<TextInput>(std::move(options)))
    { }

    AnyElement render(Window &, Context<Field> &)
    {
        Div box = div().id(u"frame").w(200).h(40).mt(shift).px(12).py(9).flexRow().itemsCenter();
        if (frame == FieldFrame::Border)
            std::move(box).border(1).borderColor(rgb(0x8c959f));
        if (frame == FieldFrame::Background || frame == FieldFrame::AfterAButton)
            std::move(box).bg(rgb(0xf0f2f4));
        if (frame == FieldFrame::AfterAButton)
            std::move(box).child(div().id(u"clear")
                                         .w(20)
                                         .h(20)
                                         .flexShrink0()
                                         .onClick([](const ClickEvent &, Window &, App &) { })
                                         .child(u"Wyczyść"));
        if (frame == FieldFrame::BorderColourOnly)
            std::move(box).borderColor(rgb(0x8c959f));
        if (frame == FieldFrame::BorderWidthOnly)
            std::move(box).border(1);
        if (frame == FieldFrame::BesideABox)
            std::move(box).child(div().w(20).h(20).flexShrink0().bg(rgb(0xd27bff)));
        return div().sizeFull().p(8).child(std::move(box).child(input));
    }
};

// A node whose role and description change.
struct Changing {
    Role role = Role::Group;
    std::u16string description = u"Pole wyboru";
    AnyElement render(Window &, Context<Changing> &)
    {
        return div().sizeFull().child(
                div().id(u"n").w(100).h(20).role(role).ariaLabel(u"Pole").ariaDescription(description));
    }
};

// A scroll view along one axis whose content is `extra` px longer than it.
struct Overflowing {
    bool horizontal;
    float extra;
    Overflowing(Context<Overflowing> &, bool h, float e) : horizontal(h), extra(e) { }
    AnyElement render(Window &, Context<Overflowing> &)
    {
        Div view = div().id(u"s").w(100).h(40);
        if (horizontal)
            std::move(view).flexRow().overflowXScroll().child(div().w(100 + extra).h(20).flexShrink0());
        else
            std::move(view).flexCol().overflowYScroll().child(div().w(50).h(40 + extra).flexShrink0());
        return div().sizeFull().child(std::move(view));
    }
};

// One element of a kind, for its line in the dump.
enum class Shown { Collapsed, Expanded, Checked, Selected, Disabled, Heading, Value, Description, LineBreak };

struct OneNode {
    Shown kind;
    explicit OneNode(Context<OneNode> &, Shown k) : kind(k) { }
    AnyElement render(Window &, Context<OneNode> &)
    {
        const auto press = [](const ClickEvent &, Window &, App &) { };
        Div d = div().w(100).h(20); // (an empty box would be offscreen)
        switch (kind) {
        case Shown::Collapsed: std::move(d).id(u"more").onClick(press).expanded(false).child(u"Więcej"); break;
        case Shown::Expanded: std::move(d).id(u"more").onClick(press).expanded(true).child(u"Więcej"); break;
        case Shown::Checked: std::move(d).id(u"done").onClick(press).checked(true).child(u"Gotowe"); break;
        case Shown::Selected: std::move(d).role(Role::Tab).selected().child(u"Dziennik"); break;
        case Shown::Disabled: std::move(d).id(u"del").onClick(press).disabled().child(u"Usuń"); break;
        case Shown::Heading: std::move(d).role(Role::Heading).ariaLevel(2).child(u"Zadania"); break;
        case Shown::Value: std::move(d).ariaLabel(u"Kolor").ariaValue(u"żółty"); break;
        case Shown::Description: std::move(d).ariaLabel(u"Kolor").ariaDescription(u"Wybierz barwę"); break;
        case Shown::LineBreak: std::move(d).child(u"Pierwsza\nDruga"); break;
        }
        return div().sizeFull().child(std::move(d));
    }
};

// A paragraph in three looks — "Zażółć" red, "gęślą" bold, "jaźń" underlined and struck
// through, italic — and a text input of its own size and colour.
constexpr std::u16string_view kStyled = u"Zażółć gęślą jaźń";
constexpr Color kRed = rgb(0xc0392b);
constexpr Color kInk = rgb(0x1f2430);
constexpr Color kBlue = rgb(0x2c6aa3);

struct StyledText {
    Entity<TextInput> field;
    explicit StyledText(Context<StyledText> &cx)
        : field(cx.newEntity<TextInput>(
                  TextInputOptions{{}, false, InputHandler::Purpose::Text, u"Łucja Żółć", u"Imię"}))
    { }
    AnyElement render(Window &, Context<StyledText> &)
    {
        TextStyleRefinement red;
        red.color = kRed;
        TextStyleRefinement bold;
        bold.fontWeight = FontWeight{FontWeight::Bold};
        TextStyleRefinement marked;
        marked.underline = UnderlineStyle{};
        marked.strikethrough = true;
        marked.fontStyle = FontStyle::Italic;
        const std::vector<TextSpan> spans{TextSpan{Range{0, 6}, red}, TextSpan{Range{7, 12}, bold},
                                          TextSpan{Range{13, 17}, marked}};
        return div()
                .sizeFull()
                .flexCol()
                .fontFamily(u"Brulion Inter")
                .textColor(kInk)
                .child(div().w(230).h(24).textSize(15).child(Text(kStyled).spans(spans)))
                .child(div().w(200).h(30).textSize(18).textColor(kBlue).child(field));
    }
};

} // namespace

Q_DECLARE_METATYPE(Shown)
Q_DECLARE_METATYPE(Live)
Q_DECLARE_METATYPE(FieldFrame)

class TestAtramentAccessibility : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void nothingBuiltWhenDisabled();
    void treeOfASmallView();
    void idsStayAcrossFrames();
    void actionsReachListeners();
    void textInputThroughTheTree();
    void listItems();
    void scrollIntoViewAndPages();
    void eventsBetweenFrames();
    void hitTest();
    void dumpLines_data();
    void dumpLines();
    void liveRegions_data();
    void liveRegions();
    void paneTitles();
    void valueTexts();
    void textInputField_data();
    void textInputField();
    void roleAndDescriptionChanges();
    void focusedNodeFollowed();
    void scrollPages_data();
    void scrollPages();
    void textAttributesOfStyledText();
    void textAttributesAtRunBoundaries_data();
    void textAttributesAtRunBoundaries();
    void textAttributesOfATextInput();
};

void TestAtramentAccessibility::nothingBuiltWhenDisabled()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view, false);
    QVERIFY(!w.accessibilityEnabled());
    QVERIFY(w.accessibilityTree().isEmpty());
    const std::size_t arenaWithout = w.lastFrameStats().arenaBytes;
    QVERIFY(h.tw.takeAccessibilityEvents().empty());
    QVERIFY(!w.performAccessibilityAction(1, AccessibilityAction::Click));

    // Turned on: the next frame builds it, and says the tree is new.
    w.setAccessibilityEnabled(true);
    QVERIFY(h.tw.frameRequested());
    h.tw.settle();
    QVERIFY(!w.accessibilityTree().isEmpty());
    QVERIFY(w.lastFrameStats().arenaBytes > arenaWithout);
    const auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::TreeReset), 1);

    // Off again: gone with the next frame, no events.
    w.setAccessibilityEnabled(false);
    h.tw.settle();
    QVERIFY(w.accessibilityTree().isEmpty());
    QCOMPARE(w.lastFrameStats().arenaBytes, arenaWithout);
    QVERIFY(h.tw.takeAccessibilityEvents().empty());
}

void TestAtramentAccessibility::treeOfASmallView()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view);
    const AccessibilityTree &tree = w.accessibilityTree();
    QCOMPARE(q(tree.dump()), QStringLiteral("window\n"
                           "  heading 1 \"Ustawienia\"\n"
                           "  button \"Zapisz zmiany\"\n"
                           "  checkBox \"Powiadomienia\" [unchecked]\n"
                           "  button \"Usuń konto\" [disabled]\n"
                           "  text \"Zażółć gęślą jaźń\"\n"
                           "  textInput \"Imię\" (Twoje imię) [focusable, editable]\n"));

    const AccessibilityNode *root = tree.root();
    QVERIFY(root);
    QCOMPARE(root->role, Role::Window);
    QCOMPARE(root->bounds, Rect::fromXYWH(0, 0, 240, 320));
    QCOMPARE(root->childCount, 6);

    const AccessibilityNode *save = findNode(tree, Role::Button, u"Zapisz zmiany");
    QVERIFY(save);
    QCOMPARE(save->bounds.left(), 8.0f);
    QCOMPARE(save->bounds.width(), 240.0f - 16);
    QCOMPARE(save->bounds.height(), 24.0f);
    QCOMPARE(tree.parentOf(*save), root);
    QCOMPARE(save->childCount, 0); // its text is its name, not nodes
    QVERIFY(save->actions & actionBit(AccessibilityAction::Click));
    QVERIFY(!(save->actions & actionBit(AccessibilityAction::Focus)));

    const AccessibilityNode *disabled = findNode(tree, Role::Button, u"Usuń konto");
    QVERIFY(disabled && disabled->states.disabled);
    QVERIFY(!(disabled->actions & actionBit(AccessibilityAction::Click)));

    const AccessibilityNode *heading = findNode(tree, Role::Heading);
    QCOMPARE(heading->level, 1);
    QVERIFY(heading->bounds.top() >= 8 && heading->bounds.bottom() <= save->bounds.top());

    const AccessibilityNode *text = findNode(tree, Role::Text, u"Zażółć gęślą jaźń");
    QVERIFY(text && text->textLayout);
    QVERIFY(text->bounds.width() > 0);

    const AccessibilityNode *input = findNode(tree, Role::TextInput);
    QVERIFY(input);
    QCOMPARE(q(input->name), QStringLiteral("Imię"));
    QCOMPARE(q(input->description), QStringLiteral("Twoje imię"));
    QVERIFY(input->value.empty());
    QVERIFY(input->states.editable && !input->states.multiline && !input->states.focused);
    QVERIFY(input->actions & actionBit(AccessibilityAction::SetValue));
    QVERIFY(input->textLayout);
    QCOMPARE(tree.find(input->id), input);
    QVERIFY(!tree.focused());
}

void TestAtramentAccessibility::idsStayAcrossFrames()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view);
    std::vector<AccessNodeId> before;
    for (const AccessibilityNode *n : w.accessibilityTree().nodes())
        before.push_back(n->id);
    QCOMPARE(before.size(), std::size_t(7));
    for (AccessNodeId id : before)
        QVERIFY(id != 0);
    QCOMPARE(std::set<AccessNodeId>(before.begin(), before.end()).size(), before.size());

    // Another frame, another name: the same nodes.
    view.update(h.app, [](Settings &s, Context<Settings> &cx) {
        s.title = u"Ustawienia konta";
        cx.notify();
    });
    h.tw.settle();
    std::vector<AccessNodeId> after;
    for (const AccessibilityNode *n : w.accessibilityTree().nodes())
        after.push_back(n->id);
    QCOMPARE(after, before);
    QCOMPARE(q(findNode(w.accessibilityTree(), Role::Heading)->name), QStringLiteral("Ustawienia konta"));

    // A node more: the others keep theirs.
    view.update(h.app, [](Settings &s, Context<Settings> &cx) {
        s.extra = true;
        cx.notify();
    });
    h.tw.settle();
    const AccessibilityTree &tree = w.accessibilityTree();
    QCOMPARE(tree.size(), std::size_t(8));
    for (AccessNodeId id : before)
        QVERIFY(tree.find(id));
    const AccessibilityNode *extra = findNode(tree, Role::Button, u"Więcej opcji");
    QVERIFY(extra);
    QCOMPARE(extra->indexInParent, 1);
}

void TestAtramentAccessibility::actionsReachListeners()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view);
    const AccessNodeId save = findNode(w.accessibilityTree(), Role::Button, u"Zapisz zmiany")->id;
    const AccessNodeId notify = findNode(w.accessibilityTree(), Role::CheckBox)->id;
    const AccessibilityNode *del = findNode(w.accessibilityTree(), Role::Button, u"Usuń konto");
    const AccessNodeId deleteId = del->id;
    const Point deleteCenter = del->bounds.center();
    h.tw.takeAccessibilityEvents();

    QVERIFY(w.performAccessibilityAction(save, AccessibilityAction::Click));
    QCOMPARE(view.read(h.app).saves, 1); // a click from the screen reader, not the mouse
    QVERIFY(!w.performAccessibilityAction(save, AccessibilityAction::Increment)); // not a slider
    QVERIFY(!w.performAccessibilityAction(save, AccessibilityAction::Focus));     // not focusable

    QVERIFY(w.performAccessibilityAction(notify, AccessibilityAction::Click));
    QVERIFY(view.read(h.app).notifications);
    h.tw.settle();
    const AccessibilityNode *box = w.accessibilityTree().find(notify);
    QVERIFY(box && box->states.checked && box->states.checkable);
    const auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::StateChanged, notify), 1);
    for (const auto &e : events) {
        if (e.type == AccessibilityEvent::Type::StateChanged)
            QVERIFY(e.changed.checked && !e.changed.disabled);
    }

    // Disabled: neither the tree nor the mouse reaches its listener.
    QVERIFY(!w.performAccessibilityAction(deleteId, AccessibilityAction::Click));
    h.tw.simulateClick(deleteCenter);
    QCOMPARE(view.read(h.app).deletes, 0);

    // A node that is gone does nothing.
    QVERIFY(!w.performAccessibilityAction(0x1234, AccessibilityAction::Click));
}

void TestAtramentAccessibility::textInputThroughTheTree()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view);
    const Entity<TextInput> field = view.read(h.app).name;
    const AccessNodeId input = findNode(w.accessibilityTree(), Role::TextInput)->id;
    h.tw.takeAccessibilityEvents();

    QVERIFY(w.performAccessibilityAction(input, AccessibilityAction::Focus));
    h.tw.settle();
    QVERIFY(field.read(h.app).focusHandle().isFocused(w));
    QCOMPARE(w.accessibilityTree().focused(), w.accessibilityTree().find(input));
    QVERIFY(w.accessibilityTree().find(input)->states.focused);
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Focus, input), 1);

    const AccessibilityActionRequest setValue{AccessibilityAction::SetValue, u"Łucja Żółć", {}, 0, {}};
    QVERIFY(w.performAccessibilityAction(input, setValue));
    QCOMPARE(q(field.read(h.app).text()), QStringLiteral("Łucja Żółć"));
    h.tw.settle();
    const AccessibilityNode *node = w.accessibilityTree().find(input);
    QCOMPARE(q(node->value), QStringLiteral("Łucja Żółć"));
    QCOMPARE(node->selection.focus, 10);
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ValueChanged, input), 1);
    for (const auto &e : events) {
        if (e.type == AccessibilityEvent::Type::ValueChanged)
            QVERIFY(e.oldText.empty());
    }

    const AccessibilityActionRequest selectRange{AccessibilityAction::SetSelection, {}, {6, 10}, 0, {}};
    QVERIFY(w.performAccessibilityAction(input, selectRange));
    h.tw.settle();
    node = w.accessibilityTree().find(input);
    QCOMPARE(node->selection.anchor, 6);
    QCOMPARE(node->selection.focus, 10);
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::SelectionChanged, input), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ValueChanged), 0);

    const AccessibilityActionRequest replaceRange{AccessibilityAction::ReplaceText, u"Lu", {0, 1}, 0, {}};
    QVERIFY(w.performAccessibilityAction(input, replaceRange));
    QCOMPARE(q(field.read(h.app).text()), QStringLiteral("Luucja Żółć"));
    h.tw.settle(); // keys move the caret over the layout on screen
    // Typing goes into the tree as well; a one-line field turns a line break into a space.
    h.tw.simulateKeystrokes(u"end");
    h.tw.simulateTyping(u"!");
    QVERIFY(w.performAccessibilityAction(
            input, AccessibilityActionRequest{AccessibilityAction::ReplaceText, u"\n", {0, 0}, 0, {}}));
    h.tw.settle();
    QCOMPARE(q(w.accessibilityTree().find(input)->value), QStringLiteral(" Luucja Żółć!"));
    // The text's characters are where the layout put them.
    node = w.accessibilityTree().find(input);
    QVERIFY(node->textLayout);
    QVERIFY(node->bounds.contains(node->textOrigin));
    QVERIFY(!w.performAccessibilityAction(input, AccessibilityAction::Increment));
}

void TestAtramentAccessibility::listItems()
{
    Harness h({200, 120});
    Entity<Rows> view = h.app.newEntity<Rows>();
    Window &w = h.open(view);
    const AccessibilityTree *tree = &w.accessibilityTree();
    const AccessibilityNode *list = findNode(*tree, Role::List);
    QVERIFY(list);
    QCOMPARE(q(list->name), QStringLiteral("Notatki"));
    QCOMPARE(list->rowCount, std::int64_t(1000));
    QVERIFY(list->scrolls && list->scrollY);
    QVERIFY(list->actions & actionBit(AccessibilityAction::ScrollForward));
    // Only the rows in view are there (and the one the view cuts), each a list item named by its
    // text, the bullet left out.
    QCOMPARE(list->childCount, 6);
    for (int i = 0; i < list->childCount; ++i) {
        const AccessibilityNode *item = tree->child(*list, i);
        QCOMPARE(item->role, Role::ListItem);
        QCOMPARE(item->rowIndex, std::int64_t(i));
        QCOMPARE(q(item->name), QStringLiteral("Wiersz %1").arg(i + 1));
        QCOMPARE(item->childCount, 0);
        QCOMPARE(item->states.selected, i == 3);
        QVERIFY(item->states.selectable);
        QVERIFY(item->actions & actionBit(AccessibilityAction::Click));
        QCOMPARE(item->bounds, Rect::fromXYWH(0, float(i) * 20, 200, 20));
        QCOMPARE(item->scrollAncestor, list->treeIndex);
    }
    QVERIFY(tree->child(*list, 5)->states.offscreen);
    QVERIFY(!tree->child(*list, 4)->states.offscreen);
    // In the dump: the rows' count, each row's index.
    const QString dump = q(tree->dump());
    QVERIFY2(dump.startsWith(u"window\n  list \"Notatki\" of 1000\n    listItem \"Wiersz 1\" #0\n"_s),
             qPrintable(dump));
    QVERIFY2(dump.contains(u"    listItem \"Wiersz 4\" #3 [selected]\n"_s), qPrintable(dump));
    QVERIFY2(dump.endsWith(u"    listItem \"Wiersz 6\" #5 [offscreen]\n"_s), qPrintable(dump));

    // A click through the tree selects the row.
    const AccessNodeId row1 = tree->child(*list, 1)->id;
    QVERIFY(w.performAccessibilityAction(row1, AccessibilityAction::Click));
    QCOMPARE(view.read(h.app).selected, std::size_t(1));
    h.tw.settle();
    tree = &w.accessibilityTree();
    QVERIFY(tree->find(row1)->states.selected);

    // A page forward: other rows, each still known by its index.
    const AccessNodeId row4 = tree->child(*findNode(*tree, Role::List), 4)->id;
    h.tw.takeAccessibilityEvents();
    QVERIFY(w.performAccessibilityAction(findNode(*tree, Role::List)->id, AccessibilityAction::ScrollForward));
    h.tw.settle();
    tree = &w.accessibilityTree();
    list = findNode(*tree, Role::List);
    QCOMPARE(list->scrollOffset.y, 87.5f);
    QCOMPARE(tree->child(*list, 0)->rowIndex, std::int64_t(4));
    QCOMPARE(tree->child(*list, 0)->id, row4);
    QVERIFY(!tree->find(row1));
    const auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ScrollChanged, list->id), 1);
    QVERIFY(countEvents(events, AccessibilityEvent::Type::Removed) >= 1);
    QVERIFY(countEvents(events, AccessibilityEvent::Type::Added) >= 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ChildrenChanged, list->id), 1);

    // Row 4 is cut at the top: brought into view.
    QVERIFY(w.performAccessibilityAction(row4, AccessibilityAction::ScrollIntoView));
    h.tw.settle();
    QCOMPARE(findNode(w.accessibilityTree(), Role::List)->scrollOffset.y, 80.0f);
    QVERIFY(w.performAccessibilityAction(findNode(w.accessibilityTree(), Role::List)->id,
                                         AccessibilityAction::ScrollBackward));
    h.tw.settle();
    QCOMPARE(findNode(w.accessibilityTree(), Role::List)->scrollOffset.y, 0.0f);
    // At the start: nothing more to scroll back.
    QVERIFY(!w.performAccessibilityAction(findNode(w.accessibilityTree(), Role::List)->id,
                                          AccessibilityAction::ScrollBackward));
}

void TestAtramentAccessibility::scrollIntoViewAndPages()
{
    Harness h({200, 200});
    Entity<Scroller> view = h.app.newEntity<Scroller>();
    Window &w = h.open(view);
    const AccessibilityTree *tree = &w.accessibilityTree();
    const AccessibilityNode *scroller = findNode(*tree, Role::ScrollView);
    QVERIFY(scroller);
    QCOMPARE(scroller->childCount, 10);
    QVERIFY(scroller->actions & actionBit(AccessibilityAction::ScrollForward));
    const AccessibilityNode *b5 = findNode(*tree, Role::Button, u"Przycisk 5");
    QVERIFY(b5 && b5->states.offscreen);
    QCOMPARE(b5->bounds.top(), 200.0f);
    QVERIFY(!findNode(*tree, Role::Button, u"Przycisk 0")->states.offscreen);
    const AccessNodeId b5id = b5->id;
    h.tw.takeAccessibilityEvents();

    QVERIFY(w.performAccessibilityAction(b5id, AccessibilityAction::ScrollIntoView));
    h.tw.settle();
    tree = &w.accessibilityTree();
    QCOMPARE(findNode(*tree, Role::ScrollView)->scrollOffset.y, 140.0f);
    b5 = tree->find(b5id);
    QVERIFY(!b5->states.offscreen);
    QCOMPARE(b5->bounds.bottom(), 100.0f);
    const auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ScrollChanged), 1);
    QVERIFY(countEvents(events, AccessibilityEvent::Type::StateChanged, b5id) == 1); // no longer offscreen
    // Already visible: nothing to do.
    QVERIFY(!w.performAccessibilityAction(b5id, AccessibilityAction::ScrollIntoView));
    // Pages to the end and no further.
    QVERIFY(w.performAccessibilityAction(findNode(*tree, Role::ScrollView)->id, AccessibilityAction::ScrollForward));
    h.tw.settle();
    QCOMPARE(findNode(w.accessibilityTree(), Role::ScrollView)->scrollOffset.y, 227.5f);
    QVERIFY(w.performAccessibilityAction(findNode(w.accessibilityTree(), Role::ScrollView)->id,
                                         AccessibilityAction::ScrollForward));
    h.tw.settle();
    QCOMPARE(findNode(w.accessibilityTree(), Role::ScrollView)->scrollOffset.y, 300.0f);
    QVERIFY(!w.performAccessibilityAction(findNode(w.accessibilityTree(), Role::ScrollView)->id,
                                          AccessibilityAction::ScrollForward));
}

void TestAtramentAccessibility::eventsBetweenFrames()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view);
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(events.size(), std::size_t(1));
    QCOMPARE(events.front().type, AccessibilityEvent::Type::TreeReset);

    // A frame that changes nothing says nothing.
    w.refresh();
    QCOMPARE(h.tw.settle(), 1);
    QVERIFY(h.tw.takeAccessibilityEvents().empty());

    const AccessNodeId heading = findNode(w.accessibilityTree(), Role::Heading)->id;
    view.update(h.app, [](Settings &s, Context<Settings> &cx) {
        s.title = u"Konto";
        s.extra = true;
        cx.notify();
    });
    h.tw.settle();
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::NameChanged, heading), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Added), 1);
    const AccessNodeId root = w.accessibilityTree().root()->id;
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ChildrenChanged, root), 1);
    for (const auto &e : events) {
        if (e.type == AccessibilityEvent::Type::Added) {
            QCOMPARE(e.parent, root);
            QCOMPARE(q(w.accessibilityTree().find(e.node)->name), QStringLiteral("Więcej opcji"));
        }
    }

    view.update(h.app, [](Settings &s, Context<Settings> &cx) {
        s.extra = false;
        cx.notify();
    });
    h.tw.settle();
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Removed), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Added), 0);

    // The focus leaving the window is an event too.
    const AccessNodeId input = findNode(w.accessibilityTree(), Role::TextInput)->id;
    QVERIFY(w.performAccessibilityAction(input, AccessibilityAction::Click)); // clicking a field focuses it
    h.tw.settle();
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::Focus, input), 1);
    w.blur();
    h.tw.settle();
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Focus), 1);
    for (const auto &e : events) {
        if (e.type == AccessibilityEvent::Type::Focus)
            QCOMPARE(e.node, AccessNodeId(0));
    }
}

void TestAtramentAccessibility::hitTest()
{
    Harness h;
    Entity<Settings> view = h.app.newEntity<Settings>();
    Window &w = h.open(view);
    const AccessibilityTree &tree = w.accessibilityTree();
    const AccessibilityNode *save = findNode(tree, Role::Button, u"Zapisz zmiany");
    QCOMPARE(tree.hitTest(save->bounds.center()), save);
    QCOMPARE(tree.hitTest({1, 1}), tree.root()); // the padding: the window itself
    QCOMPARE(tree.hitTest({-5, 10}), nullptr);
}

namespace {

const AccessibilityNode *findLive(const AccessibilityTree &tree)
{
    for (const AccessibilityNode *n : tree.nodes())
        if (n->live != Live::Off)
            return n;
    return nullptr;
}

const AccessibilityNode *findPane(const AccessibilityTree &tree)
{
    for (const AccessibilityNode *n : tree.nodes())
        if (!n->paneTitle.empty())
            return n;
    return nullptr;
}

template<class T, class F>
void change(Harness &h, Entity<T> &view, F f)
{
    view.update(h.app, [&f](T &v, Context<T> &cx) {
        f(v);
        cx.notify();
    });
    h.tw.settle();
}

} // namespace

void TestAtramentAccessibility::dumpLines_data()
{
    QTest::addColumn<Shown>("kind");
    QTest::addColumn<QString>("line");
    QTest::newRow("collapsed") << Shown::Collapsed << u"  button \"Więcej\" [collapsed]\n"_s;
    QTest::newRow("expanded") << Shown::Expanded << u"  button \"Więcej\" [expanded]\n"_s;
    QTest::newRow("checked") << Shown::Checked << u"  checkBox \"Gotowe\" [checked]\n"_s;
    QTest::newRow("selected") << Shown::Selected << u"  tab \"Dziennik\" [selected]\n"_s;
    QTest::newRow("disabled") << Shown::Disabled << u"  button \"Usuń\" [disabled]\n"_s;
    QTest::newRow("a heading's level") << Shown::Heading << u"  heading 2 \"Zadania\"\n"_s;
    QTest::newRow("a value") << Shown::Value << u"  group \"Kolor\" = \"żółty\"\n"_s;
    QTest::newRow("a description") << Shown::Description << u"  group \"Kolor\" (Wybierz barwę)\n"_s;
    QTest::newRow("a line break") << Shown::LineBreak << u"  text \"Pierwsza\\nDruga\"\n"_s;
}

void TestAtramentAccessibility::dumpLines()
{
    QFETCH(Shown, kind);
    QFETCH(QString, line);
    Harness h;
    Entity<OneNode> view = h.app.newEntity<OneNode>(kind);
    Window &w = h.open(view);
    QCOMPARE(q(w.accessibilityTree().dump()), u"window\n"_s + line);
}

void TestAtramentAccessibility::liveRegions_data()
{
    QTest::addColumn<Live>("live");
    QTest::addColumn<QString>("dump");
    QTest::addColumn<int>("announcements");
    QTest::newRow("polite") << Live::Polite << u"  group live=polite\n    text \"Zapisano 0 razy\"\n"_s << 1;
    QTest::newRow("assertive") << Live::Assertive << u"  group live=assertive\n    text \"Zapisano 0 razy\"\n"_s << 1;
    // Not live: no node of its own, its text one more text node; nothing said when it changes.
    QTest::newRow("off") << Live::Off << u"window\n  text \"Zapisano 0 razy\"\n"_s << 0;
}

void TestAtramentAccessibility::liveRegions()
{
    QFETCH(Live, live);
    QFETCH(QString, dump);
    QFETCH(int, announcements);
    Harness h;
    Entity<Regions> view = h.app.newEntity<Regions>();
    view.update(h.app, [live](Regions &r, Context<Regions> &) { r.live = live; });
    Window &w = h.open(view);
    QVERIFY2(q(w.accessibilityTree().dump()).contains(dump), qPrintable(q(w.accessibilityTree().dump())));
    const AccessibilityNode *region = findLive(w.accessibilityTree());
    QCOMPARE(region != nullptr, live != Live::Off);
    const AccessNodeId regionId = region ? region->id : 0;
    // A new tree is read whole: nothing announced.
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::LiveChanged), 0);

    // The text inside changes: said, with the region's politeness.
    change(h, view, [](Regions &r) { r.status = u"Zapisano 1 raz"; });
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::LiveChanged), announcements);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::LiveChanged, regionId), announcements);
    if (region) {
        region = w.accessibilityTree().find(regionId);
        QCOMPARE(region->live, live);
        QCOMPARE(q(spokenText(w.accessibilityTree(), *region)), u"Zapisano 1 raz"_s);
    }
    // A frame that changes nothing, or changes something else, says nothing.
    w.refresh();
    h.tw.settle();
    QVERIFY(h.tw.takeAccessibilityEvents().empty());
    change(h, view, [](Regions &r) { r.pane = u"Zadania"; });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::LiveChanged), 0);
    // Emptied: nothing to say; filled again: said.
    change(h, view, [](Regions &r) { r.status.clear(); });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::LiveChanged), 0);
    change(h, view, [](Regions &r) { r.status = u"Zapisano 2 razy — żółć"; });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::LiveChanged, regionId),
             announcements);
    // A region turned live (or quiet) with the same text says nothing.
    change(h, view, [](Regions &r) { r.live = r.live == Live::Off ? Live::Polite : Live::Off; });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::LiveChanged), 0);
}

void TestAtramentAccessibility::paneTitles()
{
    Harness h;
    Entity<Regions> view = h.app.newEntity<Regions>();
    Window &w = h.open(view);
    const QString dump = q(w.accessibilityTree().dump());
    QVERIFY2(dump.contains(u"  group paneTitle=\"Dziennik\"\n    text \"Treść sekcji\"\n"_s), qPrintable(dump));
    const AccessibilityNode *pane = findPane(w.accessibilityTree());
    QVERIFY(pane);
    QCOMPARE(pane->role, Role::Group);
    QVERIFY(pane->name.empty()); // (a title, not a name: what is inside still says its own)
    const AccessNodeId paneId = pane->id;
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::PaneChanged), 0);

    // Another title: told.
    change(h, view, [](Regions &r) { r.pane = u"Zadania na środę"; });
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::PaneChanged), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::PaneChanged, paneId), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::NameChanged), 0);
    QCOMPARE(q(w.accessibilityTree().find(paneId)->paneTitle), u"Zadania na środę"_s);
    // The same title: nothing.
    w.refresh();
    h.tw.settle();
    QVERIFY(h.tw.takeAccessibilityEvents().empty());
    // Gone: its removal is told, not a pane; back: told as it appears.
    change(h, view, [](Regions &r) { r.paneShown = false; });
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Removed), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::PaneChanged), 0);
    QVERIFY(!findPane(w.accessibilityTree()));
    change(h, view, [](Regions &r) { r.paneShown = true; });
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::Added), 1);
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::PaneChanged), 1); // (not the text in it)
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::PaneChanged, paneId), 1);
    // A title emptied is no pane any more: nothing to tell.
    change(h, view, [](Regions &r) { r.pane.clear(); });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::PaneChanged), 0);
}

void TestAtramentAccessibility::valueTexts()
{
    Harness h;
    Entity<Regions> view = h.app.newEntity<Regions>();
    Window &w = h.open(view);
    const QString dump = q(w.accessibilityTree().dump());
    QVERIFY2(dump.contains(u"  slider \"Głośność\" = 40 valueText=\"40 %\"\n"_s), qPrintable(dump));
    const AccessibilityNode *level = findNode(w.accessibilityTree(), Role::Slider);
    QVERIFY(level && level->hasRange);
    QCOMPARE(q(level->valueText), u"40 %"_s);
    QVERIFY(level->value.empty()); // (the value's text, not a value of text)
    QCOMPARE(q(spokenText(w.accessibilityTree(), *level)), u"Głośność 40 %"_s);
    const AccessNodeId id = level->id;
    h.tw.takeAccessibilityEvents();

    // The words alone change: the value did, for a screen reader.
    change(h, view, [](Regions &r) { r.levelText = u"czterdzieści procent"; });
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::ValueChanged, id), 1);
    QCOMPARE(events.size(), std::size_t(1));
    // The number and its words: one change.
    change(h, view, [](Regions &r) {
        r.level = 50;
        r.levelText = u"50 %";
    });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::ValueChanged, id), 1);
    QCOMPARE(w.accessibilityTree().find(id)->range.value, 50.0f);
    // No words: none in the dump.
    change(h, view, [](Regions &r) { r.levelText.clear(); });
    QVERIFY(q(w.accessibilityTree().dump()).contains(u"  slider \"Głośność\" = 50\n"_s));
    QCOMPARE(q(spokenText(w.accessibilityTree(), *w.accessibilityTree().find(id))), u"Głośność"_s);
}

void TestAtramentAccessibility::textInputField_data()
{
    QTest::addColumn<FieldFrame>("frame");
    QTest::addColumn<QString>("label");
    QTest::addColumn<QString>("placeholder");
    QTest::addColumn<bool>("framed"); // its node's bounds the frame's 200 × 40 box
    QTest::addColumn<QString>("name");
    QTest::addColumn<QString>("description");
    QTest::addColumn<float>("textLeft"); // where its text starts: the padding, a border, a button
    // The placeholder describes a named field and names an unnamed one (HTML-AAM's rule).
    QTest::newRow("a border, a label") << FieldFrame::Border << u"Imię"_s << u"Twoje imię"_s << true << u"Imię"_s
                                       << u"Twoje imię"_s << 21.0f;
    QTest::newRow("a background, no label") << FieldFrame::Background << QString() << u"Szukaj w notatkach…"_s << true
                                            << u"Szukaj w notatkach…"_s << QString() << 20.0f;
    QTest::newRow("a label, no placeholder")
            << FieldFrame::Border << u"Notatka"_s << QString() << true << u"Notatka"_s << QString() << 21.0f;
    QTest::newRow("neither") << FieldFrame::Background << QString() << QString() << true << QString() << QString()
                             << 20.0f;
    // Nothing drawn around it: its own box (the text's line).
    QTest::newRow("no frame drawn") << FieldFrame::None << u"Imię"_s << u"Twoje imię"_s << false << u"Imię"_s
                                    << u"Twoje imię"_s << 20.0f;
    QTest::newRow("a border's colour, no width")
            << FieldFrame::BorderColourOnly << u"Imię"_s << QString() << false << u"Imię"_s << QString() << 20.0f;
    QTest::newRow("a border's width, no colour")
            << FieldFrame::BorderWidthOnly << u"Imię"_s << QString() << false << u"Imię"_s << QString() << 21.0f;
    // A box drawn beside it (and closed before it) is not its frame.
    QTest::newRow("a drawn box beside it")
            << FieldFrame::BesideABox << u"Kolor"_s << QString() << false << u"Kolor"_s << QString() << 40.0f;
    // Another node first in the frame: the frame is not the field's alone.
    QTest::newRow("a button before it") << FieldFrame::AfterAButton << u"Źródło"_s << u"Ścieżka"_s << false
                                        << u"Źródło"_s << u"Ścieżka"_s << 40.0f;
}

void TestAtramentAccessibility::textInputField()
{
    QFETCH(FieldFrame, frame);
    QFETCH(QString, label);
    QFETCH(QString, placeholder);
    QFETCH(bool, framed);
    QFETCH(QString, name);
    QFETCH(QString, description);
    QFETCH(float, textLeft);
    Harness h;
    Entity<Field> view = h.app.newEntity<Field>(
            frame,
            TextInputOptions{
                    placeholder.toStdU16String(), false, InputHandler::Purpose::Text, {}, label.toStdU16String()});
    Window &w = h.open(view);
    const AccessibilityTree &tree = w.accessibilityTree();
    const AccessibilityNode *input = findNode(tree, Role::TextInput);
    QVERIFY2(input, qPrintable(q(tree.dump())));
    QCOMPARE(q(input->name), name);
    QCOMPARE(q(input->description), description);
    const Rect box = Rect::fromXYWH(8, 8, 200, 40);
    if (framed) {
        QCOMPARE(input->bounds, box);
    } else {
        QVERIFY(!(input->bounds == box));
        QCOMPARE(input->bounds.left(), textLeft);
        QVERIFY(input->bounds.height() < 40 - 18 + 0.5f);
    }
    // Its text stays where it is drawn; the caret's place too.
    QCOMPARE(input->textOrigin.x, textLeft);
    QVERIFY(input->bounds.contains(input->textOrigin));
    QCOMPARE(tree.hitTest(input->textOrigin + Point{2, 2}), input);
    // The frame's padding is the field's for a screen reader's touch (where it is the field's box).
    QCOMPARE(tree.hitTest({box.right() - 2, box.top() + 2}) == input, framed);
}

void TestAtramentAccessibility::roleAndDescriptionChanges()
{
    Harness h;
    Entity<Changing> view = h.app.newEntity<Changing>();
    Window &w = h.open(view);
    const AccessNodeId id = findNode(w.accessibilityTree(), Role::Group, u"Pole")->id;
    h.tw.takeAccessibilityEvents();
    change(h, view, [](Changing &c) { c.role = Role::Heading; });
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::RoleChanged, id), 1);
    QCOMPARE(events.size(), std::size_t(1));
    change(h, view, [](Changing &c) { c.description = u"Wybierz, co pokazać"; });
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::DescriptionChanged, id), 1);
    QCOMPARE(events.size(), std::size_t(1));
}

// The focused node's place is followed (a screen reader's focus frame), whose else is not; a tree
// turned on with something focused starts with its focus.
void TestAtramentAccessibility::focusedNodeFollowed()
{
    Harness h;
    Entity<Field> view = h.app.newEntity<Field>(
            FieldFrame::Border, TextInputOptions{u"Szukaj", false, InputHandler::Purpose::Text, {}, u"Szukaj"});
    Window &w = h.open(view, false);
    view.read(h.app).input.read(h.app).focusHandle().focus(w);
    h.tw.settle();
    w.setAccessibilityEnabled(true);
    h.tw.settle();
    const AccessNodeId input = findNode(w.accessibilityTree(), Role::TextInput)->id;
    auto events = h.tw.takeAccessibilityEvents();
    QCOMPARE(events.size(), std::size_t(2));
    QCOMPARE(events[0].type, AccessibilityEvent::Type::TreeReset);
    QCOMPARE(events[1].type, AccessibilityEvent::Type::Focus);
    QCOMPARE(events[1].node, input);
    // Moved: told; not moved: nothing.
    change(h, view, [](Field &f) { f.shift = 12; });
    events = h.tw.takeAccessibilityEvents();
    QCOMPARE(countEvents(events, AccessibilityEvent::Type::BoundsChanged, input), 1);
    QCOMPARE(w.accessibilityTree().find(input)->bounds, Rect::fromXYWH(8, 20, 200, 40));
    w.refresh();
    h.tw.settle();
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::BoundsChanged), 0);
    // Not focused: its moves are not told.
    w.blur();
    h.tw.settle();
    h.tw.takeAccessibilityEvents();
    change(h, view, [](Field &f) { f.shift = 0; });
    QCOMPARE(countEvents(h.tw.takeAccessibilityEvents(), AccessibilityEvent::Type::BoundsChanged), 0);
}

void TestAtramentAccessibility::scrollPages_data()
{
    QTest::addColumn<bool>("horizontal");
    QTest::addColumn<float>("extra");
    QTest::addColumn<bool>("pages");
    QTest::newRow("down, fits") << false << 0.0f << false;
    QTest::newRow("down, a pixel more") << false << 1.0f << true;
    QTest::newRow("down, much more") << false << 300.0f << true;
    QTest::newRow("across, fits") << true << 0.0f << false;
    QTest::newRow("across, a pixel more") << true << 1.0f << true;
}

// A scroll view pages (forward, backward) when there is more to see along its axis, by a pixel even.
void TestAtramentAccessibility::scrollPages()
{
    QFETCH(bool, horizontal);
    QFETCH(float, extra);
    QFETCH(bool, pages);
    Harness h;
    Entity<Overflowing> view = h.app.newEntity<Overflowing>(horizontal, extra);
    Window &w = h.open(view);
    const AccessibilityNode *s = findNode(w.accessibilityTree(), Role::ScrollView);
    QVERIFY2(s, qPrintable(q(w.accessibilityTree().dump())));
    QCOMPARE(s->scrollX, horizontal);
    QCOMPARE(s->scrollY, !horizontal);
    QCOMPARE(bool(s->actions & actionBit(AccessibilityAction::ScrollForward)), pages);
    QCOMPARE(bool(s->actions & actionBit(AccessibilityAction::ScrollBackward)), pages);
}

// --- text attributes (one place for UIA's TextPattern, later AT-SPI's and Android's)

void TestAtramentAccessibility::textAttributesOfStyledText()
{
    Harness h({240, 320}, loadFontsWithBold());
    Entity<StyledText> view = h.app.newEntity<StyledText>();
    Window &w = h.open(view);
    const AccessibilityNode *text = findNode(w.accessibilityTree(), Role::Text, kStyled);
    QVERIFY(text);
    const std::u16string_view inter = u"Brulion Inter"; // (the faces' own family name)

    const TextAttributes red = textAttributesAt(*text, *h.fonts, 2);
    QCOMPARE(red.range, (Range{0, 6}));
    QCOMPARE(q(red.family), q(inter));
    QCOMPARE(red.fontSize, 15.0f);
    QCOMPARE(red.weight.value, FontWeight::Normal);
    QCOMPARE(red.style, FontStyle::Normal);
    QVERIFY(red.color == kRed);
    QVERIFY(!red.underline && !red.strikethrough);

    // The bold word: its weight is its face's (Inter Bold), its colour the paragraph's.
    const TextAttributes bold = textAttributesAt(*text, *h.fonts, 9);
    QCOMPARE(bold.range, (Range{7, 12}));
    QCOMPARE(bold.weight.value, FontWeight::Bold);
    QCOMPARE(q(bold.family), q(inter));
    QVERIFY(bold.color == kInk);

    const TextAttributes marked = textAttributesAt(*text, *h.fonts, 14);
    QCOMPARE(marked.range, (Range{13, 17}));
    QCOMPARE(marked.style, FontStyle::Italic);
    QVERIFY(marked.underline && marked.strikethrough);
    QCOMPARE(marked.weight.value, FontWeight::Normal);
}

void TestAtramentAccessibility::textAttributesAtRunBoundaries_data()
{
    QTest::addColumn<int>("offset");
    QTest::addColumn<int>("start");
    QTest::addColumn<int>("end");
    QTest::newRow("the first character") << 0 << 0 << 6;
    QTest::newRow("the last of a run") << 5 << 0 << 6;
    QTest::newRow("a space between runs") << 6 << 6 << 7; // the paragraph's own look
    QTest::newRow("a run's first character") << 7 << 7 << 12;
    QTest::newRow("after the bold word") << 12 << 12 << 13;
    QTest::newRow("the text's end") << 17 << 13 << 17; // (an empty range there: the last run's)
    QTest::newRow("past the end") << 40 << 13 << 17;
    QTest::newRow("before the start") << -3 << 0 << 6;
}

void TestAtramentAccessibility::textAttributesAtRunBoundaries()
{
    QFETCH(int, offset);
    QFETCH(int, start);
    QFETCH(int, end);
    Harness h({240, 320}, loadFontsWithBold());
    Entity<StyledText> view = h.app.newEntity<StyledText>();
    Window &w = h.open(view);
    const AccessibilityNode *text = findNode(w.accessibilityTree(), Role::Text, kStyled);
    QVERIFY(text);
    const Range got = textAttributesAt(*text, *h.fonts, offset).range;
    QVERIFY2(got == (Range{start, end}), qPrintable(u"%1–%2"_s.arg(got.start).arg(got.end)));
}

void TestAtramentAccessibility::textAttributesOfATextInput()
{
    Harness h({240, 320}, loadFontsWithBold());
    Entity<StyledText> view = h.app.newEntity<StyledText>();
    Window &w = h.open(view);
    const AccessibilityNode *input = findNode(w.accessibilityTree(), Role::TextInput);
    QVERIFY(input);
    const TextAttributes a = textAttributesAt(*input, *h.fonts, 3);
    QCOMPARE(a.range, (Range{0, 10})); // "Łucja Żółć": one look
    QCOMPARE(a.fontSize, 18.0f);
    QVERIFY(a.color == kBlue);
    QCOMPARE(a.weight.value, FontWeight::Normal);

    // A node without laid-out text has no attributes: an empty range.
    const AccessibilityNode *root = w.accessibilityTree().root();
    QVERIFY(textAttributesAt(*root, *h.fonts, 0).range.isEmpty());
}

QTEST_GUILESS_MAIN(TestAtramentAccessibility)
#include "tst_atrament_accessibility.moc"
