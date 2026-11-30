// Atrament's accessibility bridge (src/atrament/qt/qtaccessibility.h) as Qt's own bridges see it:
// an AtramentItem in a QQuickWindow (offscreen), its QAccessibleInterface from
// QAccessible::queryAccessibleInterface, the nodes under it (roles, names, states, rectangles),
// the text and editable-text interfaces of a field, actions, a list's viewport, and the
// QAccessibleEvents a frame sends.
#include "qtaccessibility.h"
#include "qthost.h"
#include "text/fonts.h"
#include "ui/atrament.h"

#include <QAccessible>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QtTest>

#include <memory>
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

struct View {
    std::u16string title = u"Dziennik";
    int saves = 0;
    bool reminders = false;
    bool extra = false;
    Entity<TextInput> note;

    explicit View(Context<View> &cx)
        : note(cx.newEntity<TextInput>(
                  TextInputOptions{u"Napisz coś…", false, InputHandler::Purpose::Text, u"Zażółć", u"Notatka"}))
    { }

    AnyElement render(Window &, Context<View> &cx)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(10)
                .gap(6)
                .child(div().role(Role::Heading).ariaLevel(1).child(title))
                .child(div().id(u"save")
                               .h(30)
                               .onClick(cx.listener([](View &v, const ClickEvent &e, Window &, Context<View> &c) {
                                   v.saves += e.fromAccessibility ? 1 : 100;
                                   c.notify();
                               }))
                               .child(u"Zapisz"))
                .child(div().id(u"reminders")
                               .h(30)
                               .checked(reminders)
                               .onClick(cx.listener([](View &v, const ClickEvent &, Window &, Context<View> &c) {
                                   v.reminders = !v.reminders;
                                   c.notify();
                               }))
                               .child(u"Przypomnienia"))
                .child(div().h(30).child(note))
                .child(uniformList(u"rows", 50,
                                   [](std::size_t i, Window &, App &) -> AnyElement {
                                       return div()
                                               .id(ElementId(u"row", i))
                                               .h(20)
                                               .child(u"Wiersz " + u16(std::to_string(i + 1)));
                                   })
                               .itemHeight(20)
                               .wFull()
                               .h(60)
                               .ariaLabel(u"Lista"))
                .child(extra ? AnyElement(div().id(u"extra")
                                                  .h(20)
                                                  .onClick([](const ClickEvent &, Window &, App &) {})
                                                  .child(u"Nowy"))
                             : empty());
    }
};

// Two tabs, one selected.
struct Tabs {
    int section = 0;
    AnyElement render(Window &, Context<Tabs> &cx)
    {
        ArenaVector<AnyElement> tabs;
        for (int i = 0; i < 2; ++i)
            tabs.push_back(div().id(ElementId(u"tab", std::uint64_t(i)))
                                   .h(30)
                                   .role(Role::Tab)
                                   .selected(section == i)
                                   .onClick(cx.listener([i](Tabs &t, const ClickEvent &, Window &, Context<Tabs> &c) {
                                       t.section = i;
                                       c.notify();
                                   }))
                                   .child(i == 0 ? u"Dziennik" : u"Zadania"));
        return div().sizeFull().flexCol().child(div().role(Role::TabList).ariaLabel(u"Sekcje").children(tabs));
    }
};

// A grid of a header and two rows, one cell selected (as PageView's tables describe theirs).
struct Grid {
    AnyElement render(Window &, Context<Grid> &)
    {
        auto cell = [](std::u16string_view text, bool header, bool picked, std::uint64_t c) {
            return div().id(ElementId::number(c)).w(80).h(24).role(header ? Role::ColumnHeader : Role::Cell)
                    .selected(picked).child(std::u16string(text));
        };
        return div().sizeFull().flexCol().child(
                div().role(Role::Table).ariaLabel(u"Tabela").flexCol()
                        .child(div().id(u"head").flexRow().role(Role::Row)
                                       .child(cell(u"Pozycja", true, false, 0)).child(cell(u"Cena", true, false, 1)))
                        .child(div().id(u"r1").flexRow().role(Role::Row)
                                       .child(cell(u"Płytki", false, false, 0)).child(cell(u"89", false, true, 1)))
                        .child(div().id(u"r2").flexRow().role(Role::Row)
                                       .child(cell(u"Klej", false, false, 0)).child(cell(u"45", false, true, 1))));
    }
};

// A live status line, a section's pane with its title, a slider's value in words and a search
// field in its frame (300 × 40 at (10, 108)).
struct Regions {
    std::u16string status = u"Zapisano 0 razy";
    Live live = Live::Assertive;
    std::u16string pane = u"Dziennik";
    float level = 40;
    std::u16string levelText = u"40 %";
    std::u16string colour = u"żółty";
    Entity<TextInput> search;

    explicit Regions(Context<Regions> &cx)
        : search(cx.newEntity<TextInput>(
                  TextInputOptions{u"Szukaj w notatkach…", false, InputHandler::Purpose::Text, {}, u"Szukaj"}))
    { }

    AnyElement render(Window &, Context<Regions> &)
    {
        return div()
                .sizeFull()
                .flexCol()
                .p(10)
                .gap(6)
                .child(div().id(u"status").h(20).ariaLive(live).child(status))
                .child(div().id(u"pane").h(40).paneTitle(pane).child(u"Treść sekcji"))
                .child(div().id(u"level")
                               .h(20)
                               .role(Role::Slider)
                               .ariaLabel(u"Głośność")
                               .rangeValue(level, 0, 100, 10)
                               .ariaValueText(levelText))
                .child(div().id(u"frame")
                               .h(40)
                               .px(12)
                               .py(9)
                               .border(1)
                               .borderColor(rgb(0x8c959f))
                               .flexRow()
                               .itemsCenter()
                               .child(search))
                .child(div().id(u"colour").h(20).ariaLabel(u"Kolor").ariaValue(colour));
    }
};

// A focusable field, a section with its details (and more in them) and a row of buttons, as many
// as asked for.
struct Nest {
    bool section = true;
    bool more = false;
    int many = 0;
    FocusHandle focus;

    explicit Nest(Context<Nest> &cx) : focus(cx.newFocusHandle()) { }

    AnyElement render(Window &, Context<Nest> &)
    {
        ArenaVector<AnyElement> buttons;
        for (int i = 0; i < many; ++i)
            buttons.push_back(div().id(ElementId(u"b", std::uint64_t(i)))
                                      .w(10)
                                      .h(4)
                                      .flexShrink0()
                                      .onClick([](const ClickEvent &, Window &, App &) { })
                                      .child(u"Przycisk"));
        AnyElement details = div().id(u"details")
                                     .h(40)
                                     .ariaLabel(u"Szczegóły")
                                     .child(more ? AnyElement(div().id(u"more").h(20).ariaLabel(u"Więcej")) : empty());
        return div()
                .sizeFull()
                .flexCol()
                .child(div().id(u"field").h(20).trackFocus(focus).ariaLabel(u"Pole"))
                .child(section ? AnyElement(div().id(u"section").h(60).ariaLabel(u"Sekcja").child(std::move(details)))
                               : empty())
                .child(div().id(u"buttons").h(100).flexRow().flexWrap().ariaLabel(u"Przyciski").children(buttons));
    }
};

struct Recorded {
    QAccessible::Event type;
    QAccessible::Role role = QAccessible::NoRole;
    QString name;
    QString inserted;
    QAccessible::Id id = 0;
    QAccessible::State changed;
    QString message; // an announcement's
    QAccessible::AnnouncementPoliteness politeness = QAccessible::AnnouncementPoliteness::Polite;
};
std::vector<Recorded> g_events;

void recordEvent(QAccessibleEvent *event)
{
    Recorded r{event->type(), QAccessible::NoRole, {}, {}, event->uniqueId(), {}, {}, {}};
    if (QAccessibleInterface *iface = event->accessibleInterface()) {
        r.role = iface->role();
        r.name = iface->text(QAccessible::Name);
    }
    if (event->type() == QAccessible::TextUpdated)
        r.inserted = static_cast<QAccessibleTextUpdateEvent *>(event)->textInserted();
    if (event->type() == QAccessible::StateChanged)
        r.changed = static_cast<QAccessibleStateChangeEvent *>(event)->changedStates();
    if (event->type() == QAccessible::Announcement) {
        const auto *a = static_cast<QAccessibleAnnouncementEvent *>(event);
        r.message = a->message();
        r.politeness = a->politeness();
    }
    g_events.push_back(r);
}

int countAnnouncements(const QString &message, QAccessible::AnnouncementPoliteness politeness)
{
    int n = 0;
    for (const Recorded &r : g_events)
        n += r.type == QAccessible::Announcement && r.message == message && r.politeness == politeness;
    return n;
}

int countEvents(QAccessible::Event type, const QString &name = {})
{
    int n = 0;
    for (const Recorded &r : g_events)
        n += r.type == type && (name.isEmpty() || r.name == name);
    return n;
}

QAccessibleInterface *childOf(QAccessibleInterface *parent, QAccessible::Role role, const QString &name = {})
{
    for (int i = 0; i < parent->childCount(); ++i) {
        QAccessibleInterface *c = parent->child(i);
        if (c && c->role() == role && (name.isEmpty() || c->text(QAccessible::Name) == name))
            return c;
    }
    return nullptr;
}

struct Fixture {
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<View> view = app.newEntity<View>();
    QQuickWindow window;
    AtramentItem *item = nullptr;

    Fixture()
    {
        window.resize(320, 400);
        item = new AtramentItem(window.contentItem());
        item->setSize(QSizeF(320, 400));
        item->attach(app, AnyView{view.id(), &renderView<View>});
    }
    ~Fixture() { delete item; }
    Window &atrament() { return *item->atramentWindow(); }
    QAccessibleInterface *root() { return QAccessible::queryAccessibleInterface(item); }
};

} // namespace

class TestAtramentQtAccessibility : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase();
    void init();
    void cleanupTestCase();
    void itemIsTheRoot();
    void actionsAndStates();
    void textInput();
    void structureAndNames();
    void listViewport();
    void tabSelectionAsChecked();
    void tableInterfaces();
    void liveRegionsPanesAndValueTexts();
    void structureAndFocusEvents();
};

void TestAtramentQtAccessibility::initTestCase()
{
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
    QAccessible::installUpdateHandler(recordEvent);
}

void TestAtramentQtAccessibility::init()
{
    g_events.clear();
}

void TestAtramentQtAccessibility::cleanupTestCase()
{
    QAccessible::installUpdateHandler(nullptr);
}

void TestAtramentQtAccessibility::itemIsTheRoot()
{
    Fixture f;
    QVERIFY(!f.atrament().accessibilityEnabled()); // nobody asked yet
    QAccessibleInterface *root = f.root();
    QVERIFY(root && root->isValid());
    QCOMPARE(root->object(), f.item);
    QCOMPARE(root->role(), QAccessible::Client);
    QCOMPARE(root->window(), &f.window);

    // The first question turns the tree on and draws it.
    QCOMPARE(root->childCount(), 5);
    QVERIFY(f.atrament().accessibilityEnabled());
    const QAccessible::Role roles[] = {QAccessible::Heading, QAccessible::Button, QAccessible::CheckBox,
                                       QAccessible::EditableText, QAccessible::List};
    const QString names[] = {QStringLiteral("Dziennik"), QStringLiteral("Zapisz"), QStringLiteral("Przypomnienia"),
                                                                  QStringLiteral("Notatka"), QStringLiteral("Lista")};
    const QRect rootRect = root->rect();
    QCOMPARE(rootRect.size(), QSize(320, 400));
    std::vector<QAccessible::Id> ids;
    for (int i = 0; i < 5; ++i) {
        QAccessibleInterface *c = root->child(i);
        QVERIFY(c && c->isValid());
        QCOMPARE(c->role(), roles[i]);
        QCOMPARE(c->text(QAccessible::Name), names[i]);
        QCOMPARE(c->parent(), root);
        QCOMPARE(root->indexOfChild(c), i);
        QVERIFY(c->object() == nullptr);
        QCOMPARE(c->window(), &f.window);
        QVERIFY(rootRect.contains(c->rect()));
        QCOMPARE(c->rect().left(), rootRect.left() + 10);
        ids.push_back(QAccessible::uniqueId(c));
    }
    QCOMPARE(root->childAt(root->child(1)->rect().center().x(), root->child(1)->rect().center().y()), root->child(1));

    // Qt Quick lists the item among its window's children (it is accessible).
    QAccessibleInterface *windowIface = QAccessible::queryAccessibleInterface(&f.window);
    QVERIFY(windowIface);
    QVERIFY(windowIface->indexOfChild(root) >= 0);
    QCOMPARE(root->parent(), windowIface);

    // Another frame: the same interfaces, known by the same ids.
    f.atrament().refresh();
    f.atrament().draw();
    for (int i = 0; i < 5; ++i)
        QCOMPARE(QAccessible::uniqueId(root->child(i)), ids[std::size_t(i)]);
    QCOMPARE(countEvents(QAccessible::ObjectReorder), 1); // the tree when it was first built
}

void TestAtramentQtAccessibility::actionsAndStates()
{
    Fixture f;
    QAccessibleInterface *root = f.root();
    QAccessibleInterface *save = childOf(root, QAccessible::Button, QStringLiteral("Zapisz"));
    QVERIFY(save);
    QAccessibleActionInterface *actions = save->actionInterface();
    QVERIFY(actions);
    QVERIFY(actions->actionNames().contains(QAccessibleActionInterface::pressAction()));
    QVERIFY(!actions->actionNames().contains(QAccessibleActionInterface::toggleAction()));
    actions->doAction(QAccessibleActionInterface::pressAction());
    QCOMPARE(f.view.read(f.app).saves, 1);

    QAccessibleInterface *box = childOf(root, QAccessible::CheckBox);
    QVERIFY(box);
    QVERIFY(box->state().checkable);
    QVERIFY(!box->state().checked);
    QVERIFY(box->actionInterface()->actionNames().contains(QAccessibleActionInterface::toggleAction()));
    g_events.clear();
    box->actionInterface()->doAction(QAccessibleActionInterface::toggleAction());
    QVERIFY(f.view.read(f.app).reminders);
    // The frame is drawn at once: the state is there for the next question, and Qt heard of it.
    QVERIFY(box->state().checked);
    bool checkedEvent = false;
    for (const Recorded &r : g_events)
        checkedEvent = checkedEvent
                       || (r.type == QAccessible::StateChanged && r.changed.checked && r.role == QAccessible::CheckBox);
    QVERIFY(checkedEvent);
    QVERIFY(!root->child(0)->actionInterface()); // a heading does nothing
}

void TestAtramentQtAccessibility::textInput()
{
    Fixture f;
    f.window.show();
    QVERIFY(QTest::qWaitForWindowExposed(&f.window));
    QAccessibleInterface *root = f.root();
    QAccessibleInterface *field = childOf(root, QAccessible::EditableText);
    QVERIFY(field);
    QCOMPARE(field->text(QAccessible::Name), QStringLiteral("Notatka"));
    QCOMPARE(field->text(QAccessible::Description), QStringLiteral("Napisz coś…"));
    QVERIFY(field->state().editable && field->state().focusable && !field->state().multiLine);
    QAccessibleTextInterface *text = field->textInterface();
    QAccessibleEditableTextInterface *editable = field->editableTextInterface();
    QVERIFY(text && editable);
    QCOMPARE(text->characterCount(), 6);
    QCOMPARE(text->text(0, text->characterCount()), QStringLiteral("Zażółć"));
    QCOMPARE(text->cursorPosition(), 6);
    QCOMPARE(text->selectionCount(), 0);

    // Focus from the screen reader: Qt hears where it went.
    f.item->forceActiveFocus();
    QVERIFY(f.item->hasActiveFocus());
    g_events.clear();
    field->actionInterface()->doAction(QAccessibleActionInterface::setFocusAction());
    QVERIFY(field->state().focused);
    QCOMPARE(root->focusChild(), field);
    QVERIFY(countEvents(QAccessible::Focus, QStringLiteral("Notatka")) >= 1);

    g_events.clear();
    editable->insertText(6, QStringLiteral(" gęślą jaźń"));
    QCOMPARE(text->text(0, -1), QStringLiteral("Zażółć gęślą jaźń"));
    QCOMPARE(q(f.view.read(f.app).note.read(f.app).text()), QStringLiteral("Zażółć gęślą jaźń"));
    bool inserted = false;
    for (const Recorded &r : g_events)
        inserted = inserted || (r.type == QAccessible::TextUpdated && r.inserted == QStringLiteral(" gęślą jaźń"));
    QVERIFY(inserted);

    g_events.clear();
    text->setSelection(0, 7, 12);
    int start = -1, end = -1;
    text->selection(0, &start, &end);
    QCOMPARE(start, 7);
    QCOMPARE(end, 12);
    QCOMPARE(text->selectionCount(), 1);
    QCOMPARE(countEvents(QAccessible::TextSelectionChanged), 1);
    QCOMPARE(countEvents(QAccessible::TextCaretMoved), 1);

    int s = 0, e = 0;
    QCOMPARE(text->textAtOffset(9, QAccessible::WordBoundary, &s, &e), QStringLiteral("gęślą"));
    QCOMPARE(s, 7);
    QCOMPARE(e, 12);
    QCOMPARE(text->textAtOffset(2, QAccessible::CharBoundary, &s, &e), QStringLiteral("ż"));
    QCOMPARE(text->textAtOffset(0, QAccessible::NoBoundary, &s, &e), QStringLiteral("Zażółć gęślą jaźń"));
    const QRect c2 = text->characterRect(2);
    QVERIFY(!c2.isEmpty());
    QVERIFY(field->rect().contains(c2.center()));
    QCOMPARE(text->offsetAtPoint(QPoint(c2.left() + 1, c2.center().y())), 2);

    editable->replaceText(0, 6, QStringLiteral("Łódź"));
    QCOMPARE(text->text(0, -1), QStringLiteral("Łódź gęślą jaźń"));
    editable->deleteText(4, 10);
    QCOMPARE(text->text(0, -1), QStringLiteral("Łódź jaźń"));
}

void TestAtramentQtAccessibility::structureAndNames()
{
    Fixture f;
    QAccessibleInterface *root = f.root();
    QCOMPARE(root->childCount(), 5);
    for (int i = 0; i < root->childCount(); ++i)
        QVERIFY(root->child(i)); // an assistive technology has seen them all
    QAccessibleInterface *heading = root->child(0);
    g_events.clear();

    f.view.update(f.app, [](View &v, Context<View> &cx) {
        v.title = u"Kalendarz";
        v.extra = true;
        cx.notify();
    });
    f.atrament().draw();
    QCOMPARE(heading->text(QAccessible::Name), QStringLiteral("Kalendarz"));
    QCOMPARE(countEvents(QAccessible::NameChanged, QStringLiteral("Kalendarz")), 1);
    QCOMPARE(countEvents(QAccessible::ObjectCreated, QStringLiteral("Nowy")), 1);
    QCOMPARE(root->childCount(), 6);
    QAccessibleInterface *extra = childOf(root, QAccessible::Button, QStringLiteral("Nowy"));
    QVERIFY(extra);
    const QAccessible::Id extraId = QAccessible::uniqueId(extra);

    g_events.clear();
    f.view.update(f.app, [](View &v, Context<View> &cx) {
        v.extra = false;
        cx.notify();
    });
    f.atrament().draw();
    QCOMPARE(root->childCount(), 5);
    QCOMPARE(countEvents(QAccessible::ObjectDestroyed, QStringLiteral("Nowy")), 1);
    QCOMPARE(countEvents(QAccessible::ObjectHide), 1);
    // The interface answers for its last place until the event loop runs, then it is gone.
    QVERIFY(QAccessible::accessibleInterface(extraId));
    QCOMPARE(QAccessible::accessibleInterface(extraId)->parent(), root);
    QCoreApplication::processEvents();
    QVERIFY(!QAccessible::accessibleInterface(extraId));
}

void TestAtramentQtAccessibility::listViewport()
{
    Fixture f;
    QAccessibleInterface *root = f.root();
    QAccessibleInterface *list = childOf(root, QAccessible::List);
    QVERIFY(list);
    QCOMPARE(list->childCount(), 4); // three rows in 60 px, and the one cut off
    QAccessibleInterface *first = list->child(0);
    QCOMPARE(first->role(), QAccessible::ListItem);
    QCOMPARE(first->text(QAccessible::Name), QStringLiteral("Wiersz 1"));
    QVERIFY(list->child(3)->state().offscreen);
    QAccessibleViewportInterface *viewport = list->viewportInterface();
    QVERIFY(viewport);
    QVERIFY(viewport->isIndexed());
    QCOMPARE(viewport->contentSize(), QSizeF(1, 50));
    QCOMPARE(viewport->position(), QPointF(0, 0));
    QCOMPARE(viewport->viewportSize(), QSizeF(1, 3.0 / 50));
    // TalkBack scrolls a list forward with Increase, then looks at its first child.
    const QStringList names = list->actionInterface()->actionNames();
    QVERIFY(names.contains(QAccessibleActionInterface::increaseAction()));
    QVERIFY(names.contains(QAccessibleActionInterface::scrollDownAction()));
    const QRect before = first->rect();
    g_events.clear();
    list->actionInterface()->doAction(QAccessibleActionInterface::increaseAction());
    QAccessibleInterface *nowFirst = list->child(0);
    QVERIFY(nowFirst);
    QVERIFY(nowFirst->rect() != before);
    QCOMPARE(nowFirst->text(QAccessible::Name), QStringLiteral("Wiersz 3"));
    QVERIFY(viewport->position().y() > 0);
    QCOMPARE(countEvents(QAccessible::ScrollingPositionChanged), 1);
    // A row half out of view comes into it.
    QVERIFY(nowFirst->actionInterface()->actionNames().contains(QAccessibleActionInterface::showOnScreenAction()));
    nowFirst->actionInterface()->doAction(QAccessibleActionInterface::showOnScreenAction());
    QCOMPARE(list->child(0)->rect().top(), list->rect().top());
    viewport->setPosition(QPointF(0, 0));
    QCOMPARE(list->child(0)->text(QAccessible::Name), QStringLiteral("Wiersz 1"));
}

void TestAtramentQtAccessibility::tabSelectionAsChecked()
{
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<Tabs> view = app.newEntity<Tabs>();
    QQuickWindow window;
    window.resize(200, 100);
    auto item = std::make_unique<AtramentItem>(window.contentItem());
    item->setSize(QSizeF(200, 100));
    item->attach(app, AnyView{view.id(), &renderView<Tabs>});
    QAccessibleInterface *root = QAccessible::queryAccessibleInterface(item.get());
    QAccessibleInterface *list = childOf(root, QAccessible::PageTabList);
    QVERIFY(list);
    QAccessibleInterface *first = childOf(list, QAccessible::PageTab, QStringLiteral("Dziennik"));
    QAccessibleInterface *second = childOf(list, QAccessible::PageTab, QStringLiteral("Zadania"));
    QVERIFY(first && second);
    // Off Android: selected as it is.
    AtramentAccessibility::setSelectionAsChecked(false);
    QVERIFY(first->state().selectable && first->state().selected);
    QVERIFY(!first->state().checkable);
    // Android's tree (Qt's bridge passes no selected state there): checkable, checked when selected.
    AtramentAccessibility::setSelectionAsChecked(true);
    QVERIFY(first->state().checkable && first->state().checked);
    QVERIFY(first->state().selected);
    QVERIFY(second->state().checkable && !second->state().checked);
    // Choosing the other tab tells the change as a checked one too.
    g_events.clear();
    second->actionInterface()->doAction(QAccessibleActionInterface::pressAction());
    QCOMPARE(view.read(app).section, 1);
    QVERIFY(second->state().checked && !first->state().checked);
    bool checkedChange = false;
    for (const Recorded &r : g_events)
        checkedChange = checkedChange || (r.type == QAccessible::StateChanged && r.changed.checked);
    QVERIFY(checkedChange);
    // Elsewhere a selection is a selection: no checked state changes with it.
    AtramentAccessibility::setSelectionAsChecked(false);
    g_events.clear();
    first->actionInterface()->doAction(QAccessibleActionInterface::pressAction());
    QCOMPARE(view.read(app).section, 0);
    bool selectedChange = false;
    checkedChange = false;
    for (const Recorded &r : g_events) {
        selectedChange = selectedChange || (r.type == QAccessible::StateChanged && r.changed.selected);
        checkedChange = checkedChange || (r.type == QAccessible::StateChanged && r.changed.checked);
    }
    QVERIFY(selectedChange && !checkedChange);
    item.reset();
}

void TestAtramentQtAccessibility::tableInterfaces()
{
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<Grid> grid = app.newEntity<Grid>();
    QQuickWindow window;
    window.resize(320, 200);
    auto *item = new AtramentItem(window.contentItem());
    item->setSize(QSizeF(320, 200));
    item->attach(app, AnyView{grid.id(), &renderView<Grid>});
    QAccessibleInterface *root = QAccessible::queryAccessibleInterface(item);
    QVERIFY(root);
    QAccessibleInterface *table = childOf(root, QAccessible::Table, QStringLiteral("Tabela"));
    QVERIFY(table);
    QAccessibleTableInterface *t = table->tableInterface();
    QVERIFY(t);
    QCOMPARE(t->rowCount(), 3);
    QCOMPARE(t->columnCount(), 2);
    QCOMPARE(t->columnDescription(1), QStringLiteral("Cena"));
    QAccessibleInterface *price = t->cellAt(1, 1);
    QVERIFY(price);
    QCOMPARE(price->role(), QAccessible::Cell);
    QCOMPARE(price->text(QAccessible::Name), QStringLiteral("89"));
    QCOMPARE(t->cellAt(0, 0)->role(), QAccessible::ColumnHeader);
    QVERIFY(!t->cellAt(3, 0));
    QVERIFY(!t->cellAt(0, 2));
    // The selection: two cells of column 1 (the header's is not).
    QCOMPARE(t->selectedCellCount(), 2);
    QCOMPARE(t->selectedCells().size(), 2);
    QVERIFY(!t->isColumnSelected(1));
    QVERIFY(!t->isRowSelected(1));
    QVERIFY(t->selectedRows().isEmpty());
    // A cell knows where it is.
    QAccessibleTableCellInterface *c = price->tableCellInterface();
    QVERIFY(c);
    QCOMPARE(c->rowIndex(), 1);
    QCOMPARE(c->columnIndex(), 1);
    QCOMPARE(c->rowExtent(), 1);
    QCOMPARE(c->columnExtent(), 1);
    QVERIFY(c->isSelected());
    QCOMPARE(c->table(), table);
    QCOMPARE(c->columnHeaderCells().size(), 1);
    QCOMPARE(c->columnHeaderCells().front()->text(QAccessible::Name), QStringLiteral("Cena"));
    QVERIFY(t->cellAt(0, 1)->tableCellInterface()->columnHeaderCells().isEmpty());
    QVERIFY(!t->cellAt(1, 0)->tableCellInterface()->isSelected());
    // Neither a row nor anything else is a table.
    QVERIFY(!root->tableInterface());
    QVERIFY(!table->child(0)->tableInterface());
    QVERIFY(!table->tableCellInterface());
    delete item;
}

void TestAtramentQtAccessibility::liveRegionsPanesAndValueTexts()
{
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<Regions> view = app.newEntity<Regions>();
    QQuickWindow window;
    window.resize(320, 300);
    auto item = std::make_unique<AtramentItem>(window.contentItem());
    item->setSize(QSizeF(320, 300));
    item->attach(app, AnyView{view.id(), &renderView<Regions>});
    QAccessibleInterface *root = QAccessible::queryAccessibleInterface(item.get());
    QVERIFY(root);
    auto update = [&](auto f) {
        g_events.clear();
        view.update(app, [&f](Regions &r, Context<Regions> &cx) {
            f(r);
            cx.notify();
        });
        item->atramentWindow()->draw();
    };

    // A pane is named by its title (Qt has no pane: a region's label).
    QAccessibleInterface *pane = childOf(root, QAccessible::Grouping, u"Dziennik"_s);
    QVERIFY(pane);
    // A slider's value is its words; its number stays the value interface's.
    QAccessibleInterface *slider = childOf(root, QAccessible::Slider, u"Głośność"_s);
    QVERIFY(slider);
    QCOMPARE(slider->text(QAccessible::Value), u"40 %"_s);
    QVERIFY(slider->valueInterface());
    QCOMPARE(slider->valueInterface()->currentValue().toDouble(), 40.0);
    // A field's rectangle is its frame's, padding and border included.
    QAccessibleInterface *field = childOf(root, QAccessible::EditableText, u"Szukaj"_s);
    QVERIFY(field);
    QCOMPARE(field->text(QAccessible::Description), u"Szukaj w notatkach…"_s);
    QCOMPARE(field->rect().size(), QSize(300, 40));
    QCOMPARE(field->rect().topLeft() - root->rect().topLeft(), QPoint(10, 108));

    // The live status changes: its new text announced, at once (assertive).
    update([](Regions &r) { r.status = u"Zapisano 1 raz — łódź"; });
    QCOMPARE(countEvents(QAccessible::Announcement), 1);
    QCOMPARE(countAnnouncements(u"Zapisano 1 raz — łódź"_s, QAccessible::AnnouncementPoliteness::Assertive), 1);
    // Politely when polite.
    update([](Regions &r) { r.live = Live::Polite; });
    QCOMPARE(countEvents(QAccessible::Announcement), 0); // (the same text)
    update([](Regions &r) { r.status = u"Zapisano 2 razy"; });
    QCOMPARE(countAnnouncements(u"Zapisano 2 razy"_s, QAccessible::AnnouncementPoliteness::Polite), 1);

    // The pane's title changes: its name did (the closest Qt has to a pane's appearing).
    update([](Regions &r) { r.pane = u"Zadania na środę"; });
    QCOMPARE(countEvents(QAccessible::NameChanged, u"Zadania na środę"_s), 1);
    QCOMPARE(pane->text(QAccessible::Name), u"Zadania na środę"_s);
    QCOMPARE(countEvents(QAccessible::Announcement), 0);

    // A value's number changes: Qt's value changed; its words alone: the value's text did too.
    update([](Regions &r) {
        r.level = 50;
        r.levelText.clear();
    });
    QCOMPARE(countEvents(QAccessible::ValueChanged, u"Głośność"_s), 1);
    QCOMPARE(slider->text(QAccessible::Value), u"50"_s); // (no words: the number)
    // A value of words (no range): its text.
    QAccessibleInterface *colour = childOf(root, QAccessible::Grouping, u"Kolor"_s);
    QVERIFY(colour);
    QCOMPARE(colour->text(QAccessible::Value), u"żółty"_s);
    update([](Regions &r) { r.colour = u"źrebięcy"; });
    QCOMPARE(countEvents(QAccessible::ValueChanged, u"Kolor"_s), 1);
    QCOMPARE(colour->text(QAccessible::Value), u"źrebięcy"_s);
    QVERIFY(field->text(QAccessible::Value).isEmpty()); // (an empty field)

    // Nothing changed: nothing said.
    update([](Regions &) { });
    QVERIFY(g_events.empty());
    item.reset();
}

// What an assistive technology hears of a structure that changes: nothing under a node it never
// saw, the topmost of a part that went (the interfaces inside it let go quietly), 64 new nodes one
// by one and then their parent's reorder; the focus only while the item has it, the item's own when
// nothing is focused; nothing from a bridge without a window.
void TestAtramentQtAccessibility::structureAndFocusEvents()
{
    std::shared_ptr<QtPlatform> platform = std::make_shared<QtPlatform>();
    App app{platform, loadFonts()};
    Entity<Nest> view = app.newEntity<Nest>();
    QQuickWindow window;
    window.resize(320, 300);
    auto item = std::make_unique<AtramentItem>(window.contentItem());
    item->setSize(QSizeF(320, 300));
    item->attach(app, AnyView{view.id(), &renderView<Nest>});
    auto update = [&](auto f) {
        g_events.clear();
        view.update(app, [&f](Nest &n, Context<Nest> &cx) {
            f(n);
            cx.notify();
        });
        item->atramentWindow()->draw();
    };
    QAccessibleInterface *root = QAccessible::queryAccessibleInterface(item.get());
    QVERIFY(root);
    QAccessibleInterface *section = childOf(root, QAccessible::Grouping, u"Sekcja"_s);
    QAccessibleInterface *buttons = childOf(root, QAccessible::Grouping, u"Przyciski"_s);
    QVERIFY(section && buttons);

    // Under the details, never asked for: nothing told.
    update([](Nest &n) { n.more = true; });
    QCOMPARE(countEvents(QAccessible::ObjectCreated), 0);
    QAccessibleInterface *details = section->child(0);
    QVERIFY(details && details->child(0));
    const QAccessible::Id moreId = QAccessible::uniqueId(details->child(0));
    QCOMPARE(details->child(0)->text(QAccessible::Name), u"Więcej"_s);
    // The section goes: it is told, what was in it goes quietly.
    update([](Nest &n) { n.section = false; });
    QCOMPARE(countEvents(QAccessible::ObjectDestroyed), 1);
    QCOMPARE(countEvents(QAccessible::ObjectDestroyed, u"Sekcja"_s), 1);
    QCoreApplication::processEvents();
    QVERIFY(!QAccessible::accessibleInterface(moreId));

    // 70 buttons at once: 64 told one by one, then the row's reorder.
    update([](Nest &n) { n.many = 70; });
    QCOMPARE(countEvents(QAccessible::ObjectCreated), 64);
    QCOMPARE(countEvents(QAccessible::ObjectReorder), 1);
    QCOMPARE(buttons->childCount(), 70);

    // The focus: not told while the item has none; then the field's, then the item's own.
    QAccessibleInterface *field = childOf(root, QAccessible::Grouping, u"Pole"_s);
    QVERIFY(field);
    g_events.clear();
    field->actionInterface()->doAction(QAccessibleActionInterface::setFocusAction());
    QCOMPARE(countEvents(QAccessible::Focus), 0);
    item->atramentWindow()->blur();
    item->atramentWindow()->draw();
    window.show();
    QVERIFY(QTest::qWaitForWindowExposed(&window));
    item->forceActiveFocus();
    g_events.clear();
    field->actionInterface()->doAction(QAccessibleActionInterface::setFocusAction());
    QCOMPARE(countEvents(QAccessible::Focus, u"Pole"_s), 1);
    g_events.clear();
    item->atramentWindow()->blur();
    item->atramentWindow()->draw();
    int itemFocus = 0;
    for (const Recorded &r : g_events)
        itemFocus += r.type == QAccessible::Focus && r.id == QAccessible::uniqueId(root);
    QCOMPARE(itemFocus, 1);

    // A bridge whose item has no window says nothing.
    AtramentItem lone;
    g_events.clear();
    lone.accessibility()->treeChanged({AccessibilityEvent{AccessibilityEvent::Type::TreeReset, 1, 0, {}, {}}});
    QVERIFY(g_events.empty());
    item.reset();
}

QTEST_MAIN(TestAtramentQtAccessibility)
#include "tst_atrament_qt_accessibility.moc"
