// The sidebar's page tree drawn by Atrament (src/app/views/atrament/pagetree.h; docs/ATRAMENT.md "the
// shell's slice 5", step a): rows with FolderTreeModel's roles (a QStandardItemModel with them here:
// the view reads them by name, nothing else) drawn headless on Atrament's test platform — the
// indent and its guides, the icons (a folder's chevron, the journals folder's calendar, a page's
// own icon or emoji), the titles (a daily note's date in words, the notebook's own folders in the
// interface's language), an empty folder's second line, the current page; clicks and keys asking
// their actions; the current page shown; the rows following the model; the accessibility tree.
#include "pageicons.h"
#include "pagetree.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QStandardItemModel>
#include <QTest>

#include <algorithm>
#include <cmath>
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

// FolderTreeModel's roles by name, as its roleNames() gives them.
enum Role {
    TitleRole = Qt::UserRole + 1,
    PathRole,
    IsDirRole,
    DepthRole,
    ExpandedRole,
    HasChildrenRole,
    IconRole,
    SpecialRole,
    JournalDateRole,
    PageIconRole,
};

class TreeModel : public QStandardItemModel {
public:
    QHash<int, QByteArray> roleNames() const override
    {
        return {{TitleRole, "title"},      {PathRole, "path"},         {IsDirRole, "isDir"},
                {DepthRole, "depth"},      {ExpandedRole, "expanded"}, {HasChildrenRole, "hasChildren"},
                {IconRole, "fileIcon"},    {SpecialRole, "special"},   {JournalDateRole, "journalDate"},
                {PageIconRole, "pageIcon"}};
    }
};

struct Entry {
    QString path;
    QString title;
    int depth = 0;
    bool isDir = false;
    bool expanded = false;
    bool hasChildren = false;
    QString icon = u"file-text"_s;
    QString special;
    QString journalDate;
    QVariantMap pageIcon;
};

QStandardItem *row(const Entry &e)
{
    auto *item = new QStandardItem;
    item->setData(e.title, TitleRole);
    item->setData(e.path, PathRole);
    item->setData(e.isDir, IsDirRole);
    item->setData(e.depth, DepthRole);
    item->setData(e.expanded, ExpandedRole);
    item->setData(e.hasChildren, HasChildrenRole);
    item->setData(e.icon, IconRole);
    item->setData(e.special, SpecialRole);
    item->setData(e.journalDate, JournalDateRole);
    item->setData(e.pageIcon, PageIconRole);
    return item;
}

Entry page(const QString &path, const QString &title, int depth, const QVariantMap &pageIcon = {},
           const QString &journalDate = {})
{
    Entry e;
    e.path = path;
    e.title = title;
    e.depth = depth;
    e.icon = journalDate.isEmpty() ? u"file-text"_s : u"calendar"_s;
    e.journalDate = journalDate;
    e.pageIcon = pageIcon;
    return e;
}

Entry folder(const QString &path, const QString &title, int depth, bool expanded, bool hasChildren,
             const QString &special = {})
{
    Entry e;
    e.path = path;
    e.title = title;
    e.depth = depth;
    e.isDir = true;
    e.expanded = expanded;
    e.hasChildren = hasChildren;
    e.icon = special == u"journals" ? u"calendar-days"_s : expanded ? u"folder-open"_s : u"folder"_s;
    e.special = special;
    return e;
}

// A notebook's tree: the journals folder open with a daily note, a folder three levels deep, an
// empty open folder, the templates folder, pages with their own icons.
QList<Entry> notebook()
{
    return {
            folder(u"journals"_s, u"journals"_s, 0, true, true, u"journals"_s),
            page(u"journals/2026-10-13.md"_s, u"2026-10-13"_s, 1, {}, u"2026-10-13"_s),
            folder(u"Projekty"_s, u"Projekty"_s, 0, true, true),
            folder(u"Projekty/Dom"_s, u"Dom"_s, 1, true, true),
            folder(u"Projekty/Dom/Łazienka"_s, u"Łazienka"_s, 2, true, true),
            page(u"Projekty/Dom/Łazienka/Płytki.md"_s, u"Płytki"_s, 3),
            folder(u"Puste"_s, u"Puste"_s, 0, true, false),
            folder(u"templates"_s, u"templates"_s, 0, false, true),
            page(u"Zakupy.md"_s, u"Zakupy"_s, 0, {{u"kind"_s, u"emoji"_s}, {u"name"_s, u"🛒"_s}}),
            page(u"Żeglarstwo.md"_s, u"Żeglarstwo"_s, 0, {{u"kind"_s, u"app"_s}, {u"name"_s, u"sailboat"_s}}),
    };
}

// The tree inside a parent that counts the keys the tree leaves to it.
struct Around {
    at::Entity<PageTreeView> tree;
    int passed = 0;
    at::AnyElement render(at::Window &, at::Context<Around> &cx)
    {
        const at::EntityId id = cx.entityId();
        return at::div()
                .sizeFull()
                .flexCol()
                .onKeyDown([id](const at::KeyDownEvent &, at::Window &, at::App &a) {
                    a.updateEntity<Around>(id, [](Around &r, at::Context<Around> &) { ++r.passed; });
                })
                .child(tree);
    }
};

struct Harness {
    TreeModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PageTreeView> view;
    at::Entity<Around> around;
    QStringList actions;

    explicit Harness(const QList<Entry> &entries = notebook(), PageTreeLook look = {}, at::Size size = {260, 600})
        : tw(platform->newWindow(size, 1))
    {
        for (const Entry &e : entries)
            model.appendRow(row(e));
        view = app.newEntity<PageTreeView>(&model);
        view.update(app, [this, &look](PageTreeView &v, at::Context<PageTreeView> &cx) {
            v.formatDate = [](const QString &date) { return u"wt., 13 paź "_s + date.left(4); };
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            v.setLook(look, cx);
        });
        around = app.newEntity<Around>();
        around.update(app, [this](Around &a, at::Context<Around> &) { a.tree = view; });
        app.openWindow(tw, around);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const PageTreeView &tree() { return view.read(app); }
    int passed() { return around.read(app).passed; }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int r, PageTreeView::Part p) { return tree().partBounds(r, p).value_or(at::Rect{}); }
    void setLook(const PageTreeLook &look)
    {
        view.update(app, [&look](PageTreeView &v, at::Context<PageTreeView> &cx) { v.setLook(look, cx); });
        tw.settle();
    }
    void keys(std::u16string_view k)
    {
        tw.simulateKeystrokes(k);
        tw.settle();
    }
    void click(at::Point p, at::MouseButton button = at::MouseButton::Left, at::Modifiers m = {})
    {
        tw.simulateClick(p, button, m);
        tw.settle();
    }
    // The 1-px guides drawn in the guide's colour.
    int guides(const PageTreeLook &look)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p);
                q && q->background.color == look.guide && q->bounds.width() <= 1.01f)
                ++n;
        return n;
    }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name == name)
                return n;
        return nullptr;
    }
};

} // namespace

class TestAtramentPageTree : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void indentAsTheSidebar_data();
    void indentAsTheSidebar();
    void rowsAsBListItems();
    void titlesAndIcons();
    void guidesUnderTheAncestors();
    void emptyFolderSaysSo();
    void currentPageSelectedAndShown();
    void clicksAsk();
    void keysWalkAndAsk();
    void rowsFollowTheModel();
    void accessibility();
    void lookFromItsMap();
    void longTitleOnOneLine();
    void keysTakenOrLeft();
    void noModelNoRows();
    void partsByName();
};

// ShellSidebar.indent: 14 px a level (18 on touch), 8 past the fourth.
void TestAtramentPageTree::indentAsTheSidebar_data()
{
    QTest::addColumn<float>("step");
    QTest::addColumn<int>("depth");
    QTest::addColumn<float>("indent");
    QTest::newRow("top") << 14.0f << 0 << 0.0f;
    QTest::newRow("second") << 14.0f << 1 << 14.0f;
    QTest::newRow("fourth") << 14.0f << 4 << 56.0f;
    QTest::newRow("sixth") << 14.0f << 6 << 72.0f;
    QTest::newRow("touch third") << 18.0f << 3 << 54.0f;
    QTest::newRow("touch fifth") << 18.0f << 5 << 80.0f;
}

void TestAtramentPageTree::indentAsTheSidebar()
{
    QFETCH(float, step);
    QFETCH(int, depth);
    QFETCH(float, indent);
    PageTreeLook look;
    look.step = step;
    QCOMPARE(look.indent(depth), indent);
}

// A row as BListItem: the list's margins, the inset and the indent before the icon, the gap after
// it, the dense row's height.
void TestAtramentPageTree::rowsAsBListItems()
{
    Harness h;
    const PageTreeLook look;
    const at::Rect top = h.part(2, PageTreeView::Part::Row); // Projekty, depth 0
    QCOMPARE(top.left(), look.sideMargin);
    QCOMPARE(top.width(), 260 - 2 * look.sideMargin);
    QCOMPARE(top.height(), look.rowHeight);
    QCOMPARE(h.part(2, PageTreeView::Part::Icon).left(), top.left() + look.inset);
    QCOMPARE(h.part(5, PageTreeView::Part::Icon).left(), top.left() + look.inset + look.indent(3)); // Płytki
    QCOMPARE(h.part(5, PageTreeView::Part::Title).left(), h.part(5, PageTreeView::Part::Icon).right() + look.gap);
    // Rows touch: the next starts where this one ends.
    QCOMPARE(h.part(3, PageTreeView::Part::Row).top(), top.bottom());
    // On touch: a finger's row.
    PageTreeLook touch;
    touch.rowHeight = 44;
    Harness t(notebook(), touch);
    QCOMPARE(t.part(2, PageTreeView::Part::Row).height(), 44.0f);
}

// A daily note by its date in words, the notebook's own folders in the interface's language (a name
// the person chose stays), the rest by their titles; the icons as ShellSidebar's.
void TestAtramentPageTree::titlesAndIcons()
{
    Harness h;
    const PageTreeView &t = h.tree();
    QCOMPARE(t.titleOf(t.rowData(1)), u"wt., 13 paź 2026"_s);
    QCOMPARE(t.titleOf(t.rowData(0)), u"Journal"_s);
    QCOMPARE(t.titleOf(t.rowData(7)), u"Templates"_s);
    QCOMPARE(t.titleOf(t.rowData(4)), u"Łazienka"_s);
    PageTreeView::RowData renamed = t.rowData(0);
    renamed.title = u"Dziennik"_s; // (the journals folder named by the person)
    QCOMPARE(t.titleOf(renamed), u"Dziennik"_s);
    PageTreeView::RowData deepTemplates = t.rowData(7);
    deepTemplates.depth = 1; // (a "templates" inside a folder is the person's)
    QCOMPARE(t.titleOf(deepTemplates), u"templates"_s);
    QCOMPARE(PageTreeView::iconOf(t.rowData(0)), u"calendar-days"_s); // (the journals folder: its own)
    QCOMPARE(PageTreeView::iconOf(t.rowData(2)), u"chevron-down"_s);  // an open folder with children
    QCOMPARE(PageTreeView::iconOf(t.rowData(7)), u"chevron-right"_s); // a closed one
    QCOMPARE(PageTreeView::iconOf(t.rowData(6)), u"folder-open"_s);   // an empty one: its folder
    QCOMPARE(PageTreeView::iconOf(t.rowData(5)), u"file-text"_s);
    QCOMPARE(PageTreeView::iconOf(t.rowData(8)), QString()); // (its emoji instead)
    QCOMPARE(PageTreeView::iconOf(t.rowData(9)), u"sailboat"_s);
    // The emoji is drawn where the icon is, the title after it as after an icon.
    QVERIFY(h.part(8, PageTreeView::Part::Icon).width() > 0);
    QCOMPARE(h.part(8, PageTreeView::Part::Title).left(), h.part(9, PageTreeView::Part::Title).left());
    // The journals folder's calendar in the accent, the other icons faint.
    PageTreeLook look;
    look.accent = at::rgb(0xff0000);
    look.faint = at::rgb(0x00ff00);
    Harness coloured(notebook(), look);
    int accent = 0, faint = 0;
    for (const at::Primitive &p : coloured.tw.lastScene()->primitives())
        if (const auto *path = std::get_if<at::PathPrimitive>(&p)) {
            accent += path->color == look.accent;
            faint += path->color == look.faint;
        }
    QVERIFY(accent > 0);
    QVERIFY(faint > accent);
}

// A 1-px guide under each ancestor's icon, over the row's height; none on the selected row (its
// pill covers them).
void TestAtramentPageTree::guidesUnderTheAncestors()
{
    QList<Entry> deep{folder(u"A"_s, u"A"_s, 0, true, true), folder(u"A/B"_s, u"B"_s, 1, true, true),
                      page(u"A/B/C.md"_s, u"C"_s, 2)};
    PageTreeLook look;
    look.guide = at::rgb(0x00ff00);
    Harness h(deep, look);
    QCOMPARE(h.guides(look), 0 + 1 + 2);
    // Under the icon of each ancestor: its indent's x, half the icon in, the row's whole height.
    const at::Rect c = h.part(2, PageTreeView::Part::Row);
    QList<float> xs;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p);
            q && q->background.color == look.guide && q->bounds.top() >= c.top() - 0.5f) {
            xs.append(q->bounds.left() - c.left());
            QCOMPARE(q->bounds.top(), c.top());
            QCOMPARE(q->bounds.height(), c.height());
            QCOMPARE(q->bounds.width(), 1.0f);
        }
    std::sort(xs.begin(), xs.end());
    QCOMPARE(xs, (QList<float>{std::round(look.inset + look.iconSize / 2),
                               std::round(look.inset + look.indent(1) + look.iconSize / 2)}));
    look.current = u"A/B/C.md"_s;
    h.setLook(look);
    QCOMPARE(h.guides(look), 1);
}

// An open folder with nothing in it says so under its name, the row two lines tall.
void TestAtramentPageTree::emptyFolderSaysSo()
{
    Harness h;
    const PageTreeLook look;
    QVERIFY(h.part(6, PageTreeView::Part::Subtitle).height() > 0);
    QCOMPARE(h.part(6, PageTreeView::Part::Row).height(), look.rowHeightTwoLine);
    QCOMPARE(h.part(7, PageTreeView::Part::Subtitle).height(), 0.0f); // (closed: nothing said)
    QVERIFY(h.node(at::Role::ListItem, u"Puste, Empty folder") != nullptr);
}

// The look's current page: its row selected and current, shown when it is out of view.
void TestAtramentPageTree::currentPageSelectedAndShown()
{
    QList<Entry> many;
    for (int i = 0; i < 80; ++i)
        many.append(page(u"Strona %1.md"_s.arg(i), u"Strona %1"_s.arg(i), 0));
    PageTreeLook look;
    look.selected = at::rgb(0x0000ff);
    Harness h(many, look, {260, 300});
    look.current = u"Strona 70.md"_s;
    h.setLook(look);
    QCOMPARE(h.tree().currentRow(), 70);
    const at::Rect r = h.part(70, PageTreeView::Part::Row);
    QVERIFY2(r.top() >= 0 && r.bottom() <= 300, qPrintable(QString::number(r.top())));
    bool painted = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == look.selected)
            painted = painted || std::abs(q->bounds.top() - r.top()) < 0.5f;
    QVERIFY(painted);
    QVERIFY(h.node(at::Role::ListItem, u"Strona 70")->states.selected);
    // The keyboard moves the current row away; the next frames leave it there.
    h.tree().focusHandle().focus(h.window());
    h.keys(u"up up");
    QCOMPARE(h.tree().currentRow(), 68);
    h.model.setData(h.model.index(0, 0), u"Strona zero"_s, TitleRole);
    h.tw.settle();
    QCOMPARE(h.tree().currentRow(), 68);
    // The pointer over the selected row leaves it selected.
    h.tw.simulateMouseMove(h.part(70, PageTreeView::Part::Title).center());
    h.tw.settle();
    bool stillSelected = false;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == look.selected)
            stillSelected = true;
    QVERIFY(stillSelected);
    // The first row can be the current page; a page told before its row is there becomes current
    // once it comes.
    PageTreeLook first;
    first.current = u"Strona 0.md"_s;
    Harness f0(many, first, {260, 300});
    QCOMPARE(f0.tree().currentRow(), 0);
    PageTreeLook later;
    later.current = u"Nowa.md"_s;
    Harness l(notebook(), later);
    QCOMPARE(l.tree().currentRow(), -1);
    l.model.insertRow(3, row(page(u"Nowa.md"_s, u"Nowa"_s, 0)));
    l.tw.settle();
    QCOMPARE(l.tree().currentRow(), 3);
    // A folder is never the current page.
    PageTreeLook folder;
    folder.current = u"Projekty"_s;
    Harness f(notebook(), folder);
    QCOMPARE(f.tree().currentRow(), -1);
}

// A page clicked opens (Ctrl or the middle button: a new tab), a folder clicked folds.
void TestAtramentPageTree::clicksAsk()
{
    Harness h;
    h.click(h.part(5, PageTreeView::Part::Title).center());
    at::Modifiers ctrl;
    ctrl.control = true;
    h.click(h.part(8, PageTreeView::Part::Title).center(), at::MouseButton::Left, ctrl);
    h.click(h.part(9, PageTreeView::Part::Title).center(), at::MouseButton::Middle);
    h.click(h.part(3, PageTreeView::Part::Title).center());
    h.click(h.part(3, PageTreeView::Part::Title).center(), at::MouseButton::Middle); // (a folder: nothing)
    QCOMPARE(h.actions, (QStringList{u"open newTab=false path=Projekty/Dom/Łazienka/Płytki.md"_s,
                                     u"open newTab=true path=Zakupy.md"_s, u"open newTab=true path=Żeglarstwo.md"_s,
                                     u"toggle path=Projekty/Dom"_s}));
}

// ↑ / ↓ walk the rows; Enter opens a page or folds a folder; → opens a closed folder, ← closes an
// open one (and does nothing else); Delete asks to delete the current row.
void TestAtramentPageTree::keysWalkAndAsk()
{
    Harness h;
    h.tree().focusHandle().focus(h.window());
    h.keys(u"down");
    QCOMPARE(h.tree().currentRow(), 0);
    h.keys(u"down down");
    QCOMPARE(h.tree().currentRow(), 2);
    h.keys(u"enter left right");
    h.keys(u"down down down");
    QCOMPARE(h.tree().currentRow(), 5);
    h.keys(u"enter left right delete");
    h.keys(u"down down down");
    QCOMPARE(h.tree().currentRow(), 8);
    h.keys(u"up");
    QCOMPARE(h.tree().currentRow(), 7);
    h.keys(u"right left");
    QCOMPARE(h.actions, (QStringList{u"toggle path=Projekty"_s, u"toggle path=Projekty"_s,
                                     u"open newTab=false path=Projekty/Dom/Łazienka/Płytki.md"_s,
                                     u"delete path=Projekty/Dom/Łazienka/Płytki.md"_s, u"toggle path=templates"_s}));
    // ↓ on the last row stays there, ↑ on the first too.
    h.keys(u"down down down down");
    QCOMPARE(h.tree().currentRow(), 9);
    for (int i = 0; i < 12; ++i)
        h.keys(u"up");
    QCOMPARE(h.tree().currentRow(), 0);
}

// The rows follow the model: a folder opened inserts its children, closed removes them.
void TestAtramentPageTree::rowsFollowTheModel()
{
    Harness h;
    QCOMPARE(h.tree().drawnRows(), 10);
    h.model.insertRow(8, row(page(u"templates/Dziennik.md"_s, u"Dziennik"_s, 1)));
    h.tw.settle();
    QCOMPARE(h.tree().drawnRows(), 11);
    QCOMPARE(h.tree().rowData(8).title, u"Dziennik"_s);
    QVERIFY(h.part(8, PageTreeView::Part::Row).height() > 0);
    h.model.removeRows(3, 3);
    h.tw.settle();
    QCOMPARE(h.tree().drawnRows(), 8);
    QCOMPARE(h.tree().rowData(3).title, u"Puste"_s);
}

// A list named "Pages", each row a list item named by what it says, a folder expandable (expanded
// or not, ShellSidebar's words as its description), the current page selected.
void TestAtramentPageTree::accessibility()
{
    PageTreeLook look;
    look.current = u"Zakupy.md"_s;
    Harness h(notebook(), look);
    QVERIFY(h.node(at::Role::List, u"Pages") != nullptr);
    const at::AccessibilityNode *open = h.node(at::Role::ListItem, u"Projekty");
    QVERIFY(open);
    QVERIFY(open->states.expandable && open->states.expanded);
    QCOMPARE(str(open->description), u"expanded folder"_s);
    const at::AccessibilityNode *closed = h.node(at::Role::ListItem, u"Templates");
    QVERIFY(closed && closed->states.expandable && !closed->states.expanded);
    QCOMPARE(str(closed->description), u"collapsed folder"_s);
    const at::AccessibilityNode *page = h.node(at::Role::ListItem, u"Zakupy");
    QVERIFY(page && page->states.selected && !page->states.expandable);
    QVERIFY(h.node(at::Role::ListItem, u"wt., 13 paź 2026") != nullptr);
}

void TestAtramentPageTree::lookFromItsMap()
{
    const PageTreeLook look = PageTreeLook::fromMap({{u"background"_s, QColor(u"#101010"_s)},
                                                     {u"guide"_s, QColor(u"#202020"_s)},
                                                     {u"selected"_s, QColor(u"#303030"_s)},
                                                     {u"rowHeight"_s, 44},
                                                     {u"step"_s, 18},
                                                     {u"inset"_s, 14},
                                                     {u"current"_s, u"Zakupy.md"_s},
                                                     {u"uiFamily"_s, u"Inter"_s}});
    QVERIFY(look.background == at::rgb(0x101010));
    QVERIFY(look.guide == at::rgb(0x202020));
    QVERIFY(look.selected == at::rgb(0x303030));
    QCOMPARE(look.rowHeight, 44.0f);
    QCOMPARE(look.indent(2), 36.0f);
    QCOMPARE(look.inset, 14.0f);
    QCOMPARE(look.current, u"Zakupy.md"_s);
    QVERIFY(look.uiFamily == u"Inter");
    const PageTreeLook defaults = PageTreeLook::fromMap({});
    QCOMPARE(defaults.rowHeight, PageTreeLook{}.rowHeight);
}

// A long title stays on its line, cut at the row's end.
void TestAtramentPageTree::longTitleOnOneLine()
{
    Harness h({page(u"Długa.md"_s, u"Bardzo długi tytuł strony o remoncie łazienki i kuchni na wiosnę"_s, 0),
               page(u"Krótka.md"_s, u"Krótka"_s, 0)});
    QCOMPARE(h.part(0, PageTreeView::Part::Title).height(), h.part(1, PageTreeView::Part::Title).height());
    const at::Rect row = h.part(0, PageTreeView::Part::Row);
    QVERIFY(h.part(0, PageTreeView::Part::Title).right() <= row.right());
    // Its glyphs end before the row does (cut with "…", not running on under the next).
    float right = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->bounds.top() < row.bottom())
            right = std::max(right, g->bounds.right());
    QVERIFY2(right > 0 && right <= row.right(), qPrintable(QString::number(right)));
}

// The keys the tree acts on are its own; the rest (a letter, with Ctrl, with no current row) go on
// to what holds it.
void TestAtramentPageTree::keysTakenOrLeft()
{
    Harness h;
    h.tree().focusHandle().focus(h.window());
    h.keys(u"delete enter");
    QCOMPARE(h.passed(), 2); // (no current row yet)
    QVERIFY(h.actions.isEmpty());
    h.keys(u"down down down");
    QCOMPARE(h.passed(), 2);
    h.keys(u"right"); // (an open folder: nothing to do)
    QCOMPARE(h.passed(), 3);
    h.keys(u"left enter delete");
    QCOMPARE(h.passed(), 3);
    h.keys(u"down down down down down"); // templates, closed
    h.keys(u"left");                     // (a closed folder: nothing to do)
    QCOMPARE(h.passed(), 4);
    h.keys(u"right a ctrl-down");
    QCOMPARE(h.passed(), 6);
    QCOMPARE(h.tree().currentRow(), 7);
    // The first row is a row as any other.
    for (int i = 0; i < 7; ++i)
        h.keys(u"up");
    QCOMPARE(h.tree().currentRow(), 0);
    h.keys(u"enter");
    QCOMPARE(h.passed(), 6);
    QCOMPARE(h.actions, (QStringList{u"toggle path=Projekty"_s, u"toggle path=Projekty"_s, u"delete path=Projekty"_s,
                                     u"toggle path=templates"_s, u"toggle path=journals"_s}));
}

// No model: no rows, nothing asked.
void TestAtramentPageTree::noModelNoRows()
{
    auto platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw = platform->newWindow({260, 300}, 1);
    at::Entity<PageTreeView> view = app.newEntity<PageTreeView>(nullptr);
    app.openWindow(tw, view);
    tw.settle();
    QCOMPARE(view.read(app).drawnRows(), 0);
    QCOMPARE(view.read(app).rowData(0).path, QString());
}

// The parts by their names (the self-tests' AtramentView.partRect).
void TestAtramentPageTree::partsByName()
{
    QCOMPARE(PageTreeView::partNamed(u"icon"_s), PageTreeView::Part::Icon);
    QCOMPARE(PageTreeView::partNamed(u"title"_s), PageTreeView::Part::Title);
    QCOMPARE(PageTreeView::partNamed(u"subtitle"_s), PageTreeView::Part::Subtitle);
    QCOMPARE(PageTreeView::partNamed(u"row"_s), PageTreeView::Part::Row);
    QCOMPARE(PageTreeView::partNamed(u"anything"_s), PageTreeView::Part::Row);
}

QTEST_GUILESS_MAIN(TestAtramentPageTree)
#include "tst_atrament_pagetree.moc"
