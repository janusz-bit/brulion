// All pages drawn by Atrament (src/app/views/atrament/pagesview.h; docs/ATRAMENT.md "The views in
// Atrament (M3)", All pages): rows of PageListModel's roles (a QStandardItemModel with them here: the
// view reads nothing else) drawn headless on Atrament's test platform — wide, a row of columns (the
// title with the filter's matches, the folder, the change, the backlinks, the tags), narrow, the
// title over one line of details; a daily note by its date in words; the folder's subfolders above
// the pages; clicks, the menu, the keys asking their actions; the rows following the model.
#include "pagelistmodel.h"
#include "pageicons.h"
#include "pagesview.h"
#include "text/fonts.h"
#include "ui/testplatform.h"

#include <QStandardItemModel>
#include <QTest>

#include <cmath>
#include <functional>
#include <memory>

using namespace brulion;
using namespace brulion::views::atr;
using brulion::content::PageListModel;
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

QStandardItem *page(const QString &path, const QString &title, const QString &folder, const QString &modified,
                    int backlinks, const QStringList &tags, const QVariantList &matches = {}, const QString &journal = {})
{
    auto *item = new QStandardItem;
    item->setData(path, PageListModel::PathRole);
    item->setData(title, PageListModel::TitleRole);
    item->setData(folder, PageListModel::FolderRole);
    item->setData(modified, PageListModel::ModifiedLabelRole);
    item->setData(backlinks, PageListModel::BacklinksRole);
    item->setData(tags, PageListModel::TagsRole);
    item->setData(matches, PageListModel::TitleMatchesRole);
    item->setData(journal, PageListModel::JournalDateRole);
    return item;
}

struct Harness {
    QStandardItemModel model;
    std::shared_ptr<at::TestPlatform> platform = std::make_shared<at::TestPlatform>();
    at::App app{platform, loadFonts()};
    at::TestWindow &tw;
    at::Entity<PagesView> view;
    QStringList actions;

    explicit Harness(bool wide = true, const QVariantList &folders = {},
                     const std::function<void(PagesLook &)> &styled = {})
        : tw(platform->newWindow({wide ? 1000.0f : 400.0f, 700}, 1))
    {
        model.appendRow(page(u"Projekty/Łazienka.md"_s, u"Łazienka"_s, u"Projekty"_s, u"today 09:12"_s, 3,
                             {u"remont"_s, u"dom"_s}, {0, 1}));
        model.appendRow(page(u"Zakupy.md"_s, u"Zakupy"_s, QString(), u"yesterday"_s, 0, {}));
        model.appendRow(page(u"journals/2026-10-13.md"_s, u"2026-10-13"_s, u"journals"_s, u"13 Oct"_s, 1, {}, {0},
                             u"2026-10-13"_s));
        view = app.newEntity<PagesView>(&model);
        view.update(app, [this, wide, folders, styled](PagesView &v, at::Context<PagesView> &cx) {
            v.formatDate = [](const QString &date) { return u"wtorek, 13 października "_s + date.left(4); };
            v.onAction = [this](const QString &action, const QVariantMap &args) {
                QStringList parts{action};
                for (auto it = args.cbegin(); it != args.cend(); ++it)
                    parts.append(it.key() + u'=' + it.value().toString());
                actions.append(parts.join(u' '));
            };
            PagesLook look;
            look.wide = wide;
            look.folders = folders;
            look.journalsFolder = u"journals"_s;
            look.match = at::rgb(0xd03050); // (not the tags' colour)
            if (styled)
                styled(look);
            v.setLook(look, cx);
        });
        app.openWindow(tw, view);
        window().setAccessibilityEnabled(true);
        tw.settle();
    }
    const PagesView &pages() { return view.read(app); }
    at::Window &window() { return *app.windows().front(); }
    at::Rect part(int row, PagesView::Part p) { return pages().partBounds(row, p).value_or(at::Rect{}); }
    QString dump() { return str(window().accessibilityTree().dump()); }
    const at::AccessibilityNode *node(at::Role role, std::u16string_view name)
    {
        for (const at::AccessibilityNode *n : window().accessibilityTree().nodes())
            if (n->role == role && n->name.find(name) != std::u16string_view::npos)
                return n;
        return nullptr;
    }
    void keys(std::u16string_view k)
    {
        tw.simulateKeystrokes(k);
        tw.settle();
    }
    int quads(at::Color colour)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == colour)
                ++n;
        return n;
    }
    // The glyphs drawn in `colour` (the title's matches).
    int glyphs(at::Color colour)
    {
        int n = 0;
        for (const at::Primitive &p : tw.lastScene()->primitives())
            if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && g->color == colour)
                ++n;
        return n;
    }
};

// The new look's fields (Theme.newLook; DESIGN.md "Rows"), a meta size of its own.
void newLookFields(PagesLook &look, bool on)
{
    look.newLook = on;
    look.metaSize = 11;
    look.metaFamily = u"Brulion Inter";
}

QVariantList folders()
{
    return {QVariantMap{{u"path"_s, u"Projekty"_s}, {u"name"_s, u"Projekty"_s}, {u"pages"_s, 12}},
            QVariantMap{{u"path"_s, u"journals"_s}, {u"name"_s, u"journals"_s}, {u"pages"_s, 30}}};
}

} // namespace

class TestAtramentPages : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void initTestCase() { editor::atr::setPageIconFolder(QStringLiteral(BRULION_SOURCE_DIR "/assets/icons")); }
    void wideRowsDrawn();
    void narrowRowsDrawn();
    void clicksOpenAndMenus();
    void keysMoveAndOpen();
    void foldersAbovePages();
    void shownFolders_data();
    void shownFolders();
    void systemFoldersNamedInTheNewLook();
    void systemFolderNamesFromTheLook();
    void rowsFollowTheModel();
    void newLookWideRows();
    void newLookNarrowRows();
    void newLookFolders();
    void oldLookUnchanged();
    void lookFromItsMap();
};

// Wide: each page a row of columns — its title (a daily note's date in words) with the filter's
// matches in the accent and bold, its folder, its change, its backlinks ("–" for none), its tags —
// read by screen readers as its texts; the columns of all rows aligned.
void TestAtramentPages::wideRowsDrawn()
{
    Harness h;
    QCOMPARE(h.pages().drawnRows(), 3);
    const QString dump = h.dump();
    // (Each row the list's item, named by its columns' texts.)
    for (const QString &item : {u"listItem \"Łazienka Projekty today 09:12 3 #remont #dom\""_s,
                                u"listItem \"Zakupy yesterday –\""_s,
                                u"listItem \"wtorek, 13 października 2026 journals 13 Oct 1\""_s})
        QVERIFY2(dump.contains(item), qPrintable(item + u" in "_s + dump));
    QVERIFY2(!dump.contains(u"\"2026-10-13\""_s), qPrintable(dump)); // (its date in words)
    // "Łaz…": two matched characters; none on the daily note (its title is not the matched text).
    QCOMPARE(h.glyphs(h.pages().look().match), 2);
    // The columns: the folder of every row at the same x, the change beside it.
    const at::Rect folder0 = h.part(0, PagesView::Part::Folder);
    const at::Rect folder1 = h.part(1, PagesView::Part::Folder);
    QCOMPARE(folder0.left(), folder1.left());
    QVERIFY(h.part(0, PagesView::Part::Modified).left() >= folder0.right());
    QVERIFY(h.part(1, PagesView::Part::Row).top() >= h.part(0, PagesView::Part::Row).bottom() - 0.5f);
    QCOMPARE(h.part(0, PagesView::Part::Row).height(), h.pages().look().rowHeight);
    // The title 8 px into the row (its icon first); the backlinks' digits at the column's right
    // (16 px in); a thin line along the bottom of a row not current, none under the current one.
    const at::Rect row0 = h.part(0, PagesView::Part::Row);
    QCOMPARE(h.part(0, PagesView::Part::Title).left(), row0.left() + 8);
    const at::Rect links = h.part(0, PagesView::Part::Backlinks);
    float digit = -1;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && links.contains(g->bounds.center()))
            digit = std::max(digit, g->bounds.right());
    QVERIFY2(digit > links.right() - 20 && digit <= links.right() - 15, qPrintable(u"%1 in %2…%3"_s.arg(digit).arg(links.left()).arg(links.right())));
    auto dividers = [&h](const at::Rect &r) {
        int n = 0;
        for (const at::Primitive &p : h.tw.lastScene()->primitives())
            if (const auto *q = std::get_if<at::Quad>(&p); q && q->background.color == h.pages().look().divider
                && q->bounds.bottom() == r.bottom() && q->bounds.height() == 1)
                ++n;
        return n;
    };
    QCOMPARE(dividers(row0), 1);
    h.view.update(h.app, [](PagesView &v, at::Context<PagesView> &cx) { v.revealRow(0, cx); });
    h.tw.settle();
    QCOMPARE(dividers(h.part(0, PagesView::Part::Row)), 0);
    // A title longer than its column: cut there, no glyph past the folder's column.
    h.model.item(1)->setData(u"Bardzo długi tytuł strony o remoncie łazienki, kuchni, salonu, sypialni i przedpokoju w starym bloku"_s,
                             PageListModel::TitleRole);
    h.tw.settle();
    const at::Rect folder = h.part(1, PagesView::Part::Folder);
    const at::Rect row1 = h.part(1, PagesView::Part::Row);
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
            g && g->bounds.center().y > row1.top() && g->bounds.center().y < row1.bottom() && g->bounds.left() < folder.left())
            QVERIFY2(g->bounds.right() <= folder.left(), qPrintable(u"a glyph to %1, the folder at %2"_s.arg(g->bounds.right()).arg(folder.left())));
    // Scrolled to its end, the last page stays the bottom margin clear of the window's edge.
    Harness many;
    for (int i = 0; i < 40; ++i)
        many.model.appendRow(page(u"S%1.md"_s.arg(i), u"Strona %1"_s.arg(i), QString(), u"now"_s, 0, {}));
    many.view.update(many.app, [&many](PagesView &v, at::Context<PagesView> &cx) {
        v.revealRow(many.model.rowCount() - 1, cx);
    });
    many.tw.settle();
    for (int i = 0; i < 6; ++i) { // (rows measured as they come in: scrolled again to the end)
        many.tw.simulateScroll({500, 300}, {0, 100000});
        many.tw.settle();
    }
    const at::Rect last = many.part(many.model.rowCount() - 1, PagesView::Part::Row);
    QVERIFY2(last.height() > 0 && std::abs(700 - last.bottom() - many.pages().look().bottomMargin) <= 1,
             qPrintable(u"last page's bottom %1"_s.arg(last.bottom())));
}

// Narrow: the title over "folder · change · N links · #tags".
void TestAtramentPages::narrowRowsDrawn()
{
    Harness h(false);
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"Projekty · today 09:12 · 3 link(s) · #remont #dom"_s), qPrintable(dump));
    QVERIFY2(dump.contains(u"listItem \"Zakupy yesterday\""_s), qPrintable(dump)); // (no folder, links nor tags: left out)
    QVERIFY(!h.pages().partBounds(0, PagesView::Part::Folder));
    QCOMPARE(h.part(0, PagesView::Part::Row).height(), h.pages().look().rowHeightTwoLine);
    // The title 12 px into the row, no icon before it (the delegate shows only the page's own).
    QCOMPARE(h.part(0, PagesView::Part::Title).left(), h.part(0, PagesView::Part::Row).left() + 12);
    float first = 1e9;
    const at::Rect title = h.part(0, PagesView::Part::Title);
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p); g && title.contains(g->bounds.center()))
            first = std::min(first, g->bounds.left());
    QVERIFY2(first < title.left() + 4, qPrintable(u"the title's first glyph at %1, its line at %2"_s.arg(first).arg(title.left())));
}

// A click opens the page (Ctrl: its modifiers, OpenIn's new tab), a middle click in a new tab, a
// right click or a finger held asks for its menu where it was.
void TestAtramentPages::clicksOpenAndMenus()
{
    Harness h;
    h.tw.simulateClick(h.part(1, PagesView::Part::Row).center());
    QCOMPARE(h.actions.last(), u"open modifiers=0 row=1"_s);
    at::Modifiers ctrl;
    ctrl.control = true;
    h.tw.simulateClick(h.part(0, PagesView::Part::Row).center(), at::MouseButton::Left, ctrl);
    QCOMPARE(h.actions.last(), u"open modifiers=%1 row=0"_s.arg(int(Qt::ControlModifier)));
    h.tw.simulateClick(h.part(2, PagesView::Part::Row).center(), at::MouseButton::Middle);
    QCOMPARE(h.actions.last(), u"open row=2 target=tab"_s);
    const at::Point p = h.part(0, PagesView::Part::Row).center();
    h.tw.simulateClick(p, at::MouseButton::Right);
    QCOMPARE(h.actions.last(), u"menu row=0 x=%1 y=%2"_s.arg(QVariant(double(p.x)).toString(), QVariant(double(p.y)).toString()));
    QCOMPARE(h.actions.size(), 4);
    // A finger held: the menu too.
    const at::Point q = h.part(1, PagesView::Part::Row).center();
    h.tw.simulateTouchDown(q);
    h.tw.advance(std::chrono::milliseconds(700));
    h.tw.simulateTouchUp(q);
    h.tw.settle();
    QVERIFY2(h.actions.last().startsWith(u"menu row=1"_s), qPrintable(h.actions.join(u'|')));
}

// The keys while it has the focus: ↓ / ↑ move the current page (highlighted, kept in view), Enter
// opens it, Ctrl+Enter in the side panel; ↑ on the first asks to go back to the filter.
void TestAtramentPages::keysMoveAndOpen()
{
    Harness h;
    // (Nothing focused in the window: the keys go to the view, as AtramentView gives them.)
    h.view.update(h.app, [](PagesView &v, at::Context<PagesView> &cx) { v.revealRow(0, cx); });
    h.tw.settle();
    QCOMPARE(h.pages().currentRow(), 0);
    h.keys(u"down");
    QCOMPARE(h.pages().currentRow(), 1);
    h.keys(u"down down");
    QCOMPARE(h.pages().currentRow(), 2); // (the last stays)
    h.keys(u"enter");
    QCOMPARE(h.actions.last(), u"open newPane=false row=2"_s);
    h.keys(u"ctrl-enter");
    QCOMPARE(h.actions.last(), u"open newPane=true row=2"_s);
    h.keys(u"up up up");
    QCOMPARE(h.pages().currentRow(), 0);
    QCOMPARE(h.actions.last(), u"up"_s);
    h.keys(u"enter");
    QCOMPARE(h.actions.last(), u"open newPane=false row=0"_s);
    const qsizetype told = h.actions.size();
    h.keys(u"shift-enter alt-enter");
    QCOMPARE(h.actions.size(), told); // (not the list's)
    // Handled or not, as the window reports it: other keys and modifiers are not the list's.
    QVERIFY(h.tw.simulateKeystrokes(u"down"));
    QVERIFY(h.tw.simulateKeystrokes(u"enter"));
    QVERIFY(!h.tw.simulateKeystrokes(u"shift-down"));
    QVERIFY(!h.tw.simulateKeystrokes(u"x"));
    // No pages: the keys move nothing.
    Harness empty;
    empty.model.clear();
    empty.tw.settle();
    empty.keys(u"down");
    QCOMPARE(empty.pages().currentRow(), -1);
    empty.keys(u"enter");
    QVERIFY(!empty.actions.contains(u"open newPane=false row=-1"_s));
    QCOMPARE(h.actions.count(u"up"_s), 1);
    // The current row highlighted alone.
    QCOMPARE(h.pages().look().selected, PagesLook{}.selected);
}

// The folder's subfolders above its pages (the list's header: they scroll with them), "Folders"
// over them: a click opens one, a right click asks for its menu; the journals folder's icon.
void TestAtramentPages::foldersAbovePages()
{
    Harness h(true, folders());
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"heading \"Folders\""_s), qPrintable(dump));
    const at::AccessibilityNode *projekty = h.node(at::Role::ListItem, u"Projekty, 12 page(s)");
    QVERIFY2(projekty, qPrintable(dump));
    QVERIFY(projekty->bounds.bottom() <= h.part(0, PagesView::Part::Row).top() + 0.5f);
    h.tw.simulateClick(projekty->bounds.center());
    QCOMPARE(h.actions.last(), u"folder path=Projekty"_s);
    const at::AccessibilityNode *journals = h.node(at::Role::ListItem, u"journals, 30 page(s)");
    QVERIFY(journals);
    const at::Point p = journals->bounds.center();
    h.tw.simulateClick(p, at::MouseButton::Right);
    QCOMPARE(h.actions.last(), u"folderMenu path=journals x=%1 y=%2"_s.arg(QVariant(double(p.x)).toString(), QVariant(double(p.y)).toString()));
    // None: no heading.
    Harness none;
    QVERIFY(!none.dump().contains(u"Folders"_s));
}

// The new look (docs/REDESIGN.md "All pages, Tags, Graph"): a folder's path shown with its first
// segment's name in the interface's language where the look names it — the notebook's own folders
// ("journals", "templates"); deeper segments and other folders as they are.
void TestAtramentPages::shownFolders_data()
{
    QTest::addColumn<QString>("folder");
    QTest::addColumn<QString>("shown");
    QTest::newRow("journals") << u"journals"_s << u"Dziennik"_s;
    QTest::newRow("templates") << u"templates"_s << u"Szablony"_s;
    QTest::newRow("under templates") << u"templates/zadania"_s << u"Szablony/zadania"_s;
    QTest::newRow("another") << u"Projekty"_s << u"Projekty"_s;
    QTest::newRow("deeper journals") << u"Projekty/journals"_s << u"Projekty/journals"_s;
    QTest::newRow("a prefix only") << u"journalsy"_s << u"journalsy"_s;
    QTest::newRow("root") << QString() << QString();
}
void TestAtramentPages::shownFolders()
{
    QFETCH(QString, folder);
    QFETCH(QString, shown);
    const QVariantMap names{{u"journals"_s, u"Dziennik"_s}, {u"templates"_s, u"Szablony"_s}};
    QCOMPARE(shownFolder(folder, names), shown);
}

// Drawn: the subfolders' rows and the pages' folder column with those names (the look's
// `folderNames`); without them (the old look) the folders' own names.
void TestAtramentPages::systemFoldersNamedInTheNewLook()
{
    Harness h(true, folders());
    QVERIFY(h.node(at::Role::ListItem, u"journals, 30 page(s)"));
    h.view.update(h.app, [](PagesView &v, at::Context<PagesView> &cx) {
        PagesLook look = v.look();
        look.folderNames = {{u"journals"_s, u"Dziennik"_s}};
        v.setLook(look, cx);
    });
    h.tw.settle();
    QVERIFY2(h.node(at::Role::ListItem, u"Dziennik, 30 page(s)"), qPrintable(h.dump()));
    QVERIFY(!h.node(at::Role::ListItem, u"journals, 30 page(s)"));
    QVERIFY2(h.dump().contains(u"Dziennik"_s), qPrintable(h.dump()));
    // (The daily note's row: its folder column says Dziennik.)
    QVERIFY(h.pages().rowData(2).folder == u"journals"_s); // (the model's own path stays)
}

// The notebook's own folders named as the sidebar names them (systemFolderNames): "templates" always,
// "journals" only while it is the journals folder's default name; the look's `systemFolders` takes
// them (over a `folderNames` of the map), without it the map's own.
void TestAtramentPages::systemFolderNamesFromTheLook()
{
    const QVariantMap both{{u"journals"_s, u"Journal"_s}, {u"templates"_s, u"Templates"_s}};
    QCOMPARE(systemFolderNames(QString()), both);
    QCOMPARE(systemFolderNames(u"journals"_s), both);
    QCOMPARE(systemFolderNames(u"Dziennik"_s), (QVariantMap{{u"templates"_s, u"Templates"_s}}));
    const QVariantMap own{{u"x"_s, u"y"_s}};
    QCOMPARE(PagesLook::fromMap({{u"systemFolders"_s, true}, {u"folderNames"_s, own}}).folderNames, both);
    QCOMPARE(PagesLook::fromMap({{u"systemFolders"_s, true}, {u"journalsFolder"_s, u"Dni"_s}}).folderNames,
             (QVariantMap{{u"templates"_s, u"Templates"_s}}));
    QCOMPARE(PagesLook::fromMap({{u"systemFolders"_s, false}, {u"folderNames"_s, own}}).folderNames, own);
    QVERIFY(PagesLook::fromMap({}).folderNames.isEmpty());
}

// Rows inserted, removed and changed in the model: drawn as it says.
void TestAtramentPages::rowsFollowTheModel()
{
    Harness h;
    h.model.insertRow(0, page(u"Ogród.md"_s, u"Ogród"_s, QString(), u"now"_s, 0, {u"dom"_s}));
    h.tw.settle();
    QCOMPARE(h.pages().drawnRows(), 4);
    QVERIFY(h.dump().contains(u"Ogród"_s));
    h.model.removeRow(1);
    h.tw.settle();
    QVERIFY(!h.dump().contains(u"Łazienka"_s));
    h.model.item(0)->setData(u"Ogród zimą"_s, PageListModel::TitleRole);
    h.tw.settle();
    QVERIFY2(h.dump().contains(u"Ogród zimą"_s), qPrintable(h.dump()));
    // The current page the last, a row gone: the current one the new last.
    h.view.update(h.app, [&h](PagesView &v, at::Context<PagesView> &cx) { v.revealRow(h.model.rowCount() - 1, cx); });
    h.model.removeRow(h.model.rowCount() - 1);
    h.tw.settle();
    QCOMPARE(h.pages().currentRow(), h.model.rowCount() - 1);
    QCOMPARE(h.pages().rowData(-1).title, QString());
    QCOMPARE(h.pages().rowData(99).title, QString());
}

// The look from AtramentView.viewLook: colours, sizes, wide, the folders.
// The glyphs drawn inside `box` in `colour`; the tallest one's height in `tallest`.
static int glyphsIn(Harness &h, const at::Rect &box, at::Color colour, float *tallest = nullptr)
{
    int n = 0;
    for (const at::Primitive &p : h.tw.lastScene()->primitives())
        if (const auto *g = std::get_if<at::MonochromeSprite>(&p);
            g && g->color == colour && box.contains(g->bounds.center())) {
            ++n;
            if (tallest)
                *tallest = std::max(*tallest, g->bounds.height());
        }
    return n;
}

// The new look, wide (DESIGN.md "Rows"): no line under each row (dividers only between groups); the
// last change and the backlinks in meta (its size, ink faint).
void TestAtramentPages::newLookWideRows()
{
    Harness h(true, {}, [](PagesLook &l) { newLookFields(l, true); });
    const PagesLook &look = h.pages().look();
    QCOMPARE(h.quads(look.divider), 0);
    QVERIFY2(h.dump().contains(u"today 09:12"_s), qPrintable(h.dump()));
    // ("today 09:12" in ink faint, smaller than the old look's text; "3" too.)
    Harness old;
    QCOMPARE(old.quads(old.pages().look().divider), 3);
    float meta = 0;
    float text = 0;
    QVERIFY(glyphsIn(h, h.part(0, PagesView::Part::Modified), look.faint, &meta) >= 9);
    QVERIFY(glyphsIn(old, old.part(0, PagesView::Part::Modified), old.pages().look().muted, &text) >= 9);
    QVERIFY2(meta < text, qPrintable(u"meta %1, text %2"_s.arg(meta).arg(text)));
    QCOMPARE(glyphsIn(h, h.part(0, PagesView::Part::Backlinks), look.faint), 1);
}

// The new look, narrow: the last change at the title's line's end in meta; the details line the
// folder, the links and the tags.
void TestAtramentPages::newLookNarrowRows()
{
    Harness h(false, {}, [](PagesLook &l) { newLookFields(l, true); });
    const QString dump = h.dump();
    QVERIFY2(dump.contains(u"Projekty · 3 link(s) · #remont #dom"_s), qPrintable(dump));
    QVERIFY2(!dump.contains(u"Projekty · today 09:12"_s), qPrintable(dump));
    QVERIFY2(dump.contains(u"journals · 1 link(s)"_s), qPrintable(dump));
    // No icon before the title, as the old narrow row.
    QCOMPARE(h.part(0, PagesView::Part::Title).left(), h.part(0, PagesView::Part::Row).left() + 12);
    const at::Rect title = h.part(0, PagesView::Part::Title);
    const at::Rect modified = h.part(0, PagesView::Part::Modified);
    QVERIFY(!modified.isEmpty());
    QVERIFY(std::abs(modified.center().y - title.center().y) < 1.0f);
    QVERIFY(modified.left() >= title.right() - 0.5f);
    QVERIFY(modified.right() <= h.part(0, PagesView::Part::Row).right() - 12 + 0.5f);
    QVERIFY(glyphsIn(h, modified, h.pages().look().faint) >= 9);
}

// The new look's folders: the icon and the count in ink faint, the count in meta with no pill; a
// thin line between the folders and the pages (two groups).
void TestAtramentPages::newLookFolders()
{
    Harness h(true, folders(), [](PagesLook &l) { newLookFields(l, true); });
    const PagesLook &look = h.pages().look();
    QVERIFY(h.node(at::Role::ListItem, u"Projekty, 12 page(s)"));
    QCOMPARE(h.quads(look.hover), 0); // (no pill)
    QCOMPARE(h.quads(look.divider), 1);
    const at::AccessibilityNode *journals = h.node(at::Role::ListItem, u"journals, 30 page(s)");
    QVERIFY(journals);
    QCOMPARE(glyphsIn(h, journals->bounds, look.faint), 2); // ("30")
    Harness old(true, folders());
    QCOMPARE(old.quads(old.pages().look().hover), 2);
}

// With the new look off its fields change nothing: the same frame as a look without them.
void TestAtramentPages::oldLookUnchanged()
{
    for (const bool wide : {true, false}) {
        Harness before(wide, folders());
        Harness after(wide, folders(), [](PagesLook &l) { newLookFields(l, false); });
        QVERIFY(before.tw.lastScene()->primitives() == after.tw.lastScene()->primitives());
        QCOMPARE(after.dump(), before.dump());
    }
}

void TestAtramentPages::lookFromItsMap()
{
    const PagesLook look = PagesLook::fromMap({{u"text"_s, QColor(u"#102030"_s)},
                                               {u"tag"_s, QColor(u"#405060"_s)},
                                               {u"rowHeight"_s, 40},
                                               {u"rowHeightTwoLine"_s, 60},
                                               {u"sideMargin"_s, 32},
                                               {u"bottomMargin"_s, 96},
                                               {u"wide"_s, false},
                                               {u"folders"_s, folders()},
                                               {u"journalsFolder"_s, u"Dziennik"_s},
                                               {u"newLook"_s, true},
                                               {u"metaSize"_s, 11},
                                               {u"metaFamily"_s, u"Brulion Mono"_s},
                                               {u"uiFamily"_s, u"Brulion Inter"_s}});
    QCOMPARE(look.text, at::rgb(0x102030));
    QCOMPARE(look.tag, at::rgb(0x405060));
    QCOMPARE(look.rowHeight, 40.0f);
    QCOMPARE(look.rowHeightTwoLine, 60.0f);
    QCOMPARE(look.sideMargin, 32.0f);
    QCOMPARE(look.bottomMargin, 96.0f);
    QVERIFY(!look.wide);
    QCOMPARE(look.folders.size(), 2);
    QCOMPARE(look.journalsFolder, u"Dziennik"_s);
    QCOMPARE(look.uiFamily, std::u16string(u"Brulion Inter"));
    QVERIFY(look.newLook);
    QCOMPARE(look.metaSize, 11.0f);
    QCOMPARE(look.metaFamily, std::u16string(u"Brulion Mono"));
    QVERIFY(PagesLook::fromMap({}).wide);
    QVERIFY(!PagesLook::fromMap({}).newLook);
}

QTEST_MAIN(TestAtramentPages)
#include "tst_atrament_pages.moc"
