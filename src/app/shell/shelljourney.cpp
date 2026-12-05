#include "shelljourney.h"

#include "appcontroller.h"
#include "appsettings.h"
#include "uidriver.h"
#include "workspace.h"

#include <QCoreApplication>
#include <QDir>
#include <QImage>
#include <QQmlApplicationEngine>
#include <QQuickItem>
#include <QQuickWindow>
#include <QTimer>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <functional>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

// Input and item finding: uidriver.h (shared with the shell self-test and the remote control).
using uidriver::hasAncestor;
using uidriver::isA;
using uidriver::labelOf;
using uidriver::settle;
using uidriver::waitFor;

/// The text a QML file shows for `source` (qsTr() in <context>.qml), in the current language.
QString ui(const char *context, const char *source)
{
    return QCoreApplication::translate(context, source);
}

class Journey {
public:
    Journey(QQmlApplicationEngine *engine, AppController *app, const QString &outDir)
        : m_engine(engine), m_app(app), m_outDir(outDir)
    {
    }

    int run();

private:
    // ---- Reporting -------------------------------------------------------------------------------
    void log(const QString &text) const { std::fprintf(stderr, "journey: %s\n", qPrintable(text)); }
    void fail(const QString &what)
    {
        ++m_failures;
        log(u"FAIL "_s + what);
    }
    void fallback(const QString &what) { log(u"FALLBACK "_s + what); }
    void shot(const QString &name, int settleMs = 700)
    {
        settle(settleMs);
        const QImage image = m_window->grabWindow();
        const QString file = QDir(m_outDir).filePath(QString::asprintf("%02d-", ++m_shot) + name + u".png"_s);
        if (image.isNull() || !image.save(file))
            fail(u"screenshot "_s + name);
        else
            log(u"shot "_s + file);
    }

    // ---- Finding items -------------------------------------------------------------------------
    /// Visible (effectively, opacity included) and not empty.
    static bool visibleTree(const QQuickItem *item) { return uidriver::shown(item); }
    /// The item's centre is inside the window and every clipping ancestor.
    bool onScreen(const QQuickItem *item) const { return uidriver::onScreen(m_window, item); }
    /// The topmost visible item matching `pred` (popups first, then the last one painted).
    QQuickItem *find(const std::function<bool(QQuickItem *)> &pred) const { return uidriver::topmost(m_window, pred); }
    /// find(), waiting up to `timeoutMs` for such an item.
    QQuickItem *waitForItem(const std::function<bool(QQuickItem *)> &pred, int timeoutMs) const
    {
        QQuickItem *found = nullptr;
        waitFor([&] { return (found = find(pred)) != nullptr; }, timeoutMs);
        return found;
    }
    QQuickItem *findText(const QString &text, const char *within = nullptr, int timeoutMs = 3000) const
    {
        return waitForItem(
                [&](QQuickItem *item) { return labelOf(item) == text && (!within || hasAncestor(item, within)); },
                timeoutMs);
    }
    QQuickItem *findType(const char *type, const std::function<bool(QQuickItem *)> &pred = {}) const
    {
        return find([&](QQuickItem *item) { return isA(item, type) && (!pred || pred(item)); });
    }

    // ---- Input ----------------------------------------------------------------------------------
    /// Scroll the nearest flickable ancestors so that `item` is on screen.
    void scrollIntoView(QQuickItem *item)
    {
        uidriver::scrollIntoView(m_window, item, [] { settle(150); });
    }
    /// A click with the mouse, or on touch UIs (--touch, the phone runs) a tap with a finger.
    void clickAt(QPointF scenePos)
    {
        if (qEnvironmentVariableIsSet("BRULION_JOURNEY_DEBUG"))
            log(u"click %1,%2: %3"_s.arg(scenePos.x()).arg(scenePos.y()).arg(uidriver::itemsAt(m_window, scenePos)));
        if (m_touch) {
            uidriver::run(uidriver::touchTap(m_window, scenePos, 50, 250)); // a quick tap
            return;
        }
        const uidriver::ClickTiming timing{.afterMove = 20, .afterPress = 40, .afterRelease = 250};
        uidriver::run(uidriver::mouseClick(m_window, scenePos, Qt::LeftButton, Qt::NoModifier, timing));
    }
    bool click(QQuickItem *item, qreal fx = 0.5, qreal fy = 0.5)
    {
        if (!item)
            return false;
        scrollIntoView(item);
        if (!onScreen(item))
            log(u"warning: clicking an item that is not on screen: "_s + labelOf(item));
        clickAt(item->mapToScene(QPointF(item->width() * fx, item->height() * fy)));
        return true;
    }
    /// The visible item named `name` (objectName), waiting for it like findText().
    QQuickItem *findName(const QString &name, int timeoutMs = 3000) const
    {
        return waitForItem([&](QQuickItem *item) { return item->objectName() == name; }, timeoutMs);
    }
    bool clickName(const QString &name)
    {
        if (QQuickItem *item = findName(name))
            return click(item);
        log(u"no visible item named \""_s + name + u'"');
        return false;
    }
    bool clickText(const QString &text, const char *within = nullptr)
    {
        if (QQuickItem *item = findText(text, within))
            return click(item);
        log(u"no visible item with the text \""_s + text + u'"');
        return false;
    }
    bool key(int key, Qt::KeyboardModifiers modifiers = Qt::NoModifier, const QString &text = QString())
    {
        return uidriver::sendKey(m_window, key, modifiers, text, 30);
    }
    void type(const QString &text)
    {
        uidriver::run(uidriver::typeText(m_window, text, uidriver::KeyDelivery::FocusItem, 30, 150));
    }

    // ---- The app ----------------------------------------------------------------------------------
    QString view() const { return m_app->currentView(); }
    bool narrow() const { return m_window->width() < 900; }
    QObject *drawer() const { return m_window->findChild<QObject *>(u"shellDrawer"_s); }
    bool editorHasKeyboard() const
    {
        return waitFor([this] {
            const QQuickItem *f = m_window->activeFocusItem();
            return f && isA(f, "InlineEditor");
        });
    }
    QQuickItem *today() const
    {
        return findType("ContentJournalDay", [](QQuickItem *day) { return day->property("isToday").toBool(); });
    }
    QString todayPath() const
    {
        return m_app->workspace()->journalPath(m_app->today());
    }
    bool fileHas(const QString &path, const QString &text) const
    {
        return m_app->workspace()->readFile(path).contains(text);
    }
    void closePopups()
    {
        if (QObject *d = drawer(); d && d->property("visible").toBool()) {
            QMetaObject::invokeMethod(d, "close");
            waitFor([d] { return !d->property("visible").toBool(); }, 1500);
        }
    }
    /// Phones: the drawer, through the top bar's ☰.
    bool openDrawer()
    {
        QQuickItem *menu = m_window->findChild<QQuickItem *>(u"topBarMenu"_s);
        if (!menu || !menu->isVisible() || !click(menu)) {
            log(u"no visible ☰ on the top bar"_s);
            return false;
        }
        return waitFor([this] { return drawer() && drawer()->property("opened").toBool(); }, 2000);
    }
    /// Open a view the way a user does: the sidebar's rail (wide), the bottom bar or the drawer
    /// (phone).
    void go(const QString &viewName, const char *sidebarText, const char *bottomText = nullptr)
    {
        closePopups();
        bool clicked = false;
        if (narrow() && bottomText)
            clicked = clickText(ui("ShellBottomNav", bottomText), "ShellBottomNav");
        if (!clicked && narrow() && sidebarText && openDrawer()) {
            if (!m_drawerShot) {
                m_drawerShot = true;
                shot(u"drawer"_s, 500);
            }
            // (The drawer's places: one column with the pages, DESIGN.md "Drawer (phone)".)
            clicked = clickText(ui("ShellDrawerPlaces", sidebarText), "ShellDrawerPlaces");
        }
        if (!clicked && !narrow() && sidebarText)
            clicked = clickText(ui("ShellRail", sidebarText), "ShellRail");
        if (!clicked) {
            fallback(u"navigate to "_s + viewName);
            m_app->navigate({ { u"view"_s, viewName } });
        }
        if (!waitFor([&] { return view() == viewName; }, 3000))
            fail(u"view "_s + viewName + u" opens (now: "_s + view() + u')');
        closePopups();
        settle(300);
    }
    /// A top bar "More" menu item (`shotName`: a screenshot of the open menu first), in its
    /// submenu `submenu` if given ("Notebook").
    bool moreMenu(const char *itemText, const QString &shotName = QString(), const char *submenu = nullptr)
    {
        closePopups();
        if (!clickText(ui("ShellTopBar", "More"), "ShellTopBar"))
            return false;
        settle(300);
        if (!shotName.isEmpty())
            shot(shotName, 300);
        const bool inSubmenu = submenu && clickText(ui("ShellTopBar", submenu));
        if (inSubmenu)
            settle(300);
        if ((!submenu || inSubmenu) && clickText(ui("ShellTopBar", itemText)))
            return true;
        key(Qt::Key_Escape); // close the menu again
        settle(200);
        return false;
    }

    /// Click the first link whose URL contains `needle` in the rendered texts under `root`
    /// (found with Text.linkAt(), clicked in the middle of its line). False when none is shown.
    bool clickLink(QQuickItem *root, const QString &needle)
    {
        const QList<QQuickItem *> inside = uidriver::allItems(root);
        for (QQuickItem *item : inside) {
            if (!visibleTree(item) || !onScreen(item) || item->metaObject()->indexOfMethod("linkAt(double,double)") < 0)
                continue;
            for (qreal y = 2; y < item->height(); y += 4) {
                for (qreal x = 2; x < item->width(); x += 6) {
                    QString link;
                    QMetaObject::invokeMethod(item, "linkAt", qReturnArg(link), x, y);
                    if (!link.contains(needle))
                        continue;
                    qreal bottom = y;
                    for (QString below = link; below == link && bottom < item->height(); bottom += 1)
                        QMetaObject::invokeMethod(item, "linkAt", qReturnArg(below), x + 4, bottom + 1);
                    const QPointF point = item->mapToScene(QPointF(x + 6, (y + bottom) / 2));
                    if (qEnvironmentVariableIsSet("BRULION_JOURNEY_DEBUG"))
                        log(u"link %1 at %2,%3"_s.arg(link).arg(point.x()).arg(point.y()));
                    clickAt(point);
                    return true;
                }
            }
        }
        return false;
    }

    void emptyNotebook();
    void longTitles();
    void intro();
    void onboarding();
    void writeInToday();
    void calendar();
    void tasks();
    void pageThroughLink();
    void search();
    void graph();
    void sync();
    void importExport();
    void history();
    void settings();

    QQmlApplicationEngine *m_engine;
    AppController *m_app;
    QString m_outDir;
    QQuickWindow *m_window = nullptr;
    int m_shot = 0;
    int m_failures = 0;
    bool m_drawerShot = false;
    const bool m_touch = QCoreApplication::arguments().contains(u"--touch"_s);
};

void Journey::intro()
{
    // The first start: the intro's four steps (IntroView). Polish is chosen (the settings step
    // switches to English at the end), the theme the run started with is kept.
    if (m_app->status() != u"onboarding" || !m_app->introPending())
        return;
    const auto next = [this](const QString &what) {
        if (!clickName(u"introContinue"_s))
            fail(u"the intro's Continue ("_s + what + u')');
    };
    if (!findName(u"introStep_language"_s, 5000))
        fail(u"the intro's language step shows"_s);
    shot(u"intro-language"_s, 1200);
    if (!clickName(u"introLanguage_pl"_s)) {
        fallback(u"choose Polish in the intro"_s);
        m_app->settings()->setLanguage(u"pl"_s);
    }
    if (!waitFor([this] { return m_app->settings()->language() == u"pl"; }))
        fail(u"the intro switches to Polish"_s);
    shot(u"intro-language-polish"_s, 900);
    next(u"language"_s);
    if (!findName(u"introStep_look"_s))
        fail(u"the intro's look step shows"_s);
    const bool light = m_app->settings()->themeMode() == u"light";
    if (!clickName(light ? u"introTheme_light"_s : u"introTheme_graphite"_s))
        fail(u"the intro's theme tiles"_s);
    shot(u"intro-look"_s, 900);
    next(u"look"_s);
    if (!findName(u"introStep_permissions"_s))
        fail(u"the intro's permissions step shows"_s);
    shot(u"intro-permissions"_s, 900);
    next(u"permissions"_s);
    if (!findName(u"introStep_notes"_s))
        fail(u"the intro's notes step shows"_s);
    if (!clickName(u"introJournal_document"_s)
        || !waitFor([this] {
               // One choice: the journal's and new pages' style (docs/REDESIGN.md "First start").
               const QVariantMap config = m_app->settings()->newNotebookConfig();
               return config.value(u"journalMode"_s).toString() == u"document"
                       && config.value(u"pageMode"_s).toString() == u"document";
           }))
        fail(u"the intro's style of notes (the journal and new pages)"_s);
    if (!clickName(u"introJournal_outline"_s)) // back to the sample notebook's outline
        fail(u"the intro's journal mode (outline)"_s);
    shot(u"intro-notes"_s, 900);
    // The desktop's "Start writing" opens a new notebook in the suggested folder at once
    // (docs/REDESIGN.md "First start"); the journey takes the sample notebook: "Choose another…"
    // leads to the start screen.
    if (m_app->isDesktop()) {
        if (!findName(u"introNotebookFolder"_s) || !clickName(u"introChooseNotebook"_s))
            fail(u"the intro's notebook folder and Choose another…"_s);
    } else {
        next(u"Choose a notebook"_s);
    }
    if (!waitFor([this] { return !m_app->introPending(); }))
        fail(u"the intro ends"_s);
}

void Journey::onboarding()
{
    if (!waitFor([this] { return m_app->status() == u"onboarding" || m_app->status() == u"ready"; }, 20000)) {
        fail(u"the app starts (status: "_s + m_app->status() + u')');
        return;
    }
    intro();
    if (m_app->status() == u"onboarding") {
        shot(u"onboarding"_s, 1200);
        if (!clickText(ui("OnboardingView", "Try the sample notebook"))) {
            fallback(u"open the sample notebook"_s);
            m_app->openDemoVault();
        }
    }
    if (!waitFor([this] { return m_app->status() == u"ready" && m_app->workspace()->ready(); }, 30000))
        fail(u"the sample notebook opens"_s);
    // The sample notebook opens on its guide page; the journal is one click away.
    waitFor([this] { return !view().isEmpty(); }, 5000);
    shot(u"sample-guide"_s, 1500);
    go(u"journals"_s, "Journals", "Journal");
    if (!waitFor([this] { return today() != nullptr; }, 5000))
        fail(u"the journals show today"_s);
    shot(u"journals"_s, 1500);
}

void Journey::writeInToday()
{
    QQuickItem *day = today();
    if (!day) {
        fail(u"today's journal is shown"_s);
        return;
    }
    // A click at the end of the day's last block (ContentJournalDay.begin(), what a click on the
    // day's prompt or below its blocks does).
    QMetaObject::invokeMethod(day, "begin");
    if (!editorHasKeyboard()) {
        fail(u"today's journal starts editing"_s);
        return;
    }
    auto *editor = day->property("editor").value<QQuickItem *>();
    // The editor creates its suggestion popup the first time there is something to complete.
    const auto suggesting = [&] {
        return waitFor(
                [&] {
                    const auto *suggestions = editor ? editor->property("suggestions").value<QObject *>() : nullptr;
                    return suggestions && suggestions->property("visible").toBool();
                },
                2000);
    };

    key(Qt::Key_End);
    key(Qt::Key_Return);
    type(u"Plan na wieczór"_s);
    key(Qt::Key_Return);
    key(Qt::Key_Tab);
    type(u"Nakarmić żółwia Franka"_s);
    key(Qt::Key_Return);
    type(u"Zobacz też [[Remo"_s);
    if (!suggesting())
        fail(u"[[ shows page suggestions"_s);
    shot(u"journal-link-suggestions"_s, 400);
    key(Qt::Key_Return);
    settle(200);
    key(Qt::Key_End);
    key(Qt::Key_Return);
    shot(u"journal-outline"_s, 300);
    type(u"/zad"_s);
    if (!suggesting())
        fail(u"/ shows the slash menu"_s);
    key(Qt::Key_Return);
    settle(200);
    type(u"Kupić bilety do kina /przyp"_s);
    if (!suggesting())
        fail(u"/przyp shows the slash menu"_s);
    shot(u"journal-slash-menu"_s, 400);
    key(Qt::Key_Return);
    if (!findText(ui("BReminderDialog", "New reminder"))) {
        fail(u"the slash command opens the reminder dialog"_s);
    } else {
        shot(u"reminder-dialog"_s, 600);
        if (!clickText(ui("BReminderDialog", "tomorrow 8:00")))
            fail(u"the quick pick 'tomorrow 8:00'"_s);
        shot(u"reminder-dialog-picked"_s, 400);
        if (!clickText(ui("BReminderDialog", "Save")))
            fail(u"the reminder dialog saves"_s);
    }
    const QString tomorrow = m_app->today(1);
    if (!waitFor([&] { return fileHas(todayPath(), u"Kupić bilety do kina ⏰ "_s + tomorrow + u" 08:00"_s); }, 3000))
        fail(u"the task with its reminder is written: "_s + m_app->workspace()->readFile(todayPath()).right(200));
    if (!fileHas(todayPath(), u"\t- Nakarmić żółwia Franka"_s) && !fileHas(todayPath(), u"  - Nakarmić żółwia Franka"_s))
        fail(u"Tab indented the block"_s);
    key(Qt::Key_Escape);
    key(Qt::Key_Escape);
    shot(u"journal-written"_s, 900);
}

void Journey::calendar()
{
    go(u"calendar"_s, "Calendar", "Calendar");
    shot(u"calendar"_s, 1200);
    // The next day (keyboard: → in the month grid), where the reminder is.
    key(Qt::Key_Right);
    shot(u"calendar-tomorrow"_s, 800);
}

void Journey::tasks()
{
    go(u"tasks"_s, "Tasks", "Tasks");
    shot(u"tasks"_s, 1200);
    QQuickItem *row = findType("TasksRow", [](QQuickItem *r) {
        // Its `task`: the delegate's model object (roles as properties) or a map; without one
        // the row's own `text` (a required property).
        const QVariant task = r->property("task");
        const QString text = !task.isValid() ? r->property("text").toString()
                             : task.canConvert<QObject *>() && task.value<QObject *>()
                                     ? task.value<QObject *>()->property("text").toString()
                                     : task.toMap().value(u"text"_s).toString();
        return text.contains(u"Kupić bilety do kina"_s);
    });
    const QList<QQuickItem *> inside = row ? uidriver::allItems(row) : QList<QQuickItem *>();
    const auto box = std::ranges::find_if(
            inside, [](const QQuickItem *item) { return isA(item, "TaskBox") && visibleTree(item); });
    if (box == inside.cend()) {
        fail(u"the new task is listed with a checkbox"_s);
        return;
    }
    click(*box);
    if (!waitFor([&] { return fileHas(todayPath(), u"- [x] Kupić bilety do kina"_s); }, 3000))
        fail(u"ticking the task off writes [x]"_s);
    shot(u"tasks-done"_s, 600);
}

void Journey::pageThroughLink()
{
    go(u"journals"_s, "Journals", "Journal");
    QQuickItem *day = nullptr;
    waitFor([&] { return (day = today()) != nullptr; });
    if (!day) {
        fail(u"today's journal is shown again"_s);
        return;
    }
    // Where today's heading is right after the view opened and a moment later: the list must
    // not jump under the user's pointer.
    const qreal earlyY = day->mapToScene(QPointF(0, 0)).y();
    shot(u"journals-again-early"_s, 30);
    settle(900);
    const qreal lateY = day->mapToScene(QPointF(0, 0)).y();
    if (std::abs(lateY - earlyY) > 2)
        fail(u"the journal list jumps after opening: today's heading moved from y=%1 to y=%2"_s.arg(earlyY).arg(lateY));
    // A [[Remont mieszkania]] link in today's rendered text.
    if (!clickLink(day, u"Remont"_s)) {
        fallback(u"open Remont mieszkania (no link found on screen)"_s);
        m_app->openPage(u"Projekty/Remont mieszkania.md"_s);
    }
    if (!waitFor([this] { return view() == u"page" && m_app->currentRoute().value(u"path"_s).toString().contains(u"Remont"_s); })) {
        fail(u"a link in the journal opens its page (now: "_s + view() + u')');
        m_app->openPage(u"Projekty/Remont mieszkania.md"_s);
    }
    shot(u"page"_s, 1200);
    // Down to its references (under the blocks).
    if (QQuickItem *editor = findType("BlockEditor", [](QQuickItem *e) { return e->objectName() == u"pageEditor"; })) {
        if (auto *list = editor->property("listView").value<QQuickItem *>()) {
            QMetaObject::invokeMethod(list, "positionViewAtEnd");
            shot(u"page-references"_s, 900);
        }
    } else {
        fail(u"the page view has its editor"_s);
    }
}

void Journey::search()
{
    go(u"search"_s, "Search", "Search");
    settle(400);
    if (const QQuickItem *focus = m_window->activeFocusItem(); !focus || !focus->inherits("QQuickTextInput")) {
        if (!click(findType("BSearchField")))
            fail(u"the search field"_s);
    }
    type(u"zolw"_s);
    settle(900);
    const bool found = find([](QQuickItem *item) {
                           return labelOf(item).contains(u"żółw"_s, Qt::CaseInsensitive) && hasAncestor(item, "SearchView");
                       }) != nullptr;
    if (!found)
        fail(u"searching \"zolw\" shows \"żółw\""_s);
    shot(u"search-zolw"_s, 300);
}

void Journey::graph()
{
    go(u"graph"_s, "Graph");
    shot(u"graph"_s, 2500);
}

void Journey::sync()
{
    closePopups();
    if (narrow())
        openDrawer();
    if (!click(findType("ShellSyncFooter"), 0.25, 0.5) || !waitFor([this] { return view() == u"sync"; })) {
        fallback(u"open the sync center (the sidebar's sync footer)"_s);
        m_app->navigate({ { u"view"_s, u"sync"_s } });
    }
    closePopups();
    shot(u"sync"_s, 1000);
    if (clickText(ui("SyncView", "Nextcloud"), "BTabButton"))
        shot(u"sync-nextcloud"_s, 800);
    else
        fail(u"the Nextcloud tab"_s);
}

void Journey::importExport()
{
    closePopups();
    bool opened = false;
    if (!narrow()) {
        // The top bar's search field, then "> ": the commands.
        if (clickText(ui("ShellTopBar", "Search or type a command…"), "ShellTopBar")) {
            settle(300);
            type(u">"_s);
            opened = true;
        }
    } else {
        opened = moreMenu("Command palette");
    }
    if (opened && waitFor([this] {
            QObject *palette = m_window->findChild<QObject *>(u"shellPalette"_s);
            return palette && palette->property("opened").toBool();
        })) {
        type(u"import"_s);
        shot(u"palette-import"_s, 400);
        key(Qt::Key_Return);
    } else {
        fallback(u"open import and export (command palette)"_s);
        m_app->navigate({ { u"view"_s, u"importExport"_s } });
    }
    if (!waitFor([this] { return view() == u"importExport"; }))
        fail(u"import and export opens"_s);
    shot(u"import"_s, 1000);
    if (clickText(ui("ImportExportView", "Export"), "BTabButton"))
        shot(u"export"_s, 800);
    else
        fail(u"the Export tab"_s);
}

void Journey::history()
{
    go(u"journals"_s, "Journals", "Journal");
    QQuickItem *day = nullptr;
    waitFor([&] { return (day = today()) != nullptr; });
    // Today's own button (every day has one).
    const QString openText = ui("ContentJournalDay", "Open as page");
    QQuickItem *open = day ? find([&](QQuickItem *item) {
        return labelOf(item) == openText && item->isEnabled() && (isA(item, "BButton") || isA(item, "BIconButton"))
               && day->isAncestorOf(item);
    })
                           : nullptr;
    if (!open || !click(open) || !waitFor([this] { return view() == u"journal"; })) {
        fallback(u"open today as a page"_s);
        m_app->openJournal(m_app->today());
    }
    settle(600);
    if (!moreMenu("History") || !waitFor([this] { return view() == u"history"; })) {
        fallback(u"open the page history (top bar menu)"_s);
        m_app->navigate({ { u"view"_s, u"history"_s }, { u"path"_s, todayPath() } });
    }
    shot(u"history"_s, 1200);
}

void Journey::longTitles()
{
    // Long Polish names: the top bar, the page header, the sidebar and All pages.
    const QString path = u"Projekty/Konstantynopolitańczykowianeczka i niedźwiedź — notatki z wyprawy do Szczebrzeszyna.md"_s;
    const QString text = u"- Chrząszcz brzmi w trzcinie w Szczebrzeszynie [[Remont mieszkania]]\n"_s
                         u"- Najdłuższe polskie słowo: dziewięćsetdziewięćdziesięciodziewięcioletni\n"_s;
    if (!m_app->workspace()->writeFile(path, text))
        fail(u"the note with the long title is written"_s);
    settle(500);
    m_app->openPage(path);
    waitFor([&] { return m_app->currentRoute().value(u"path"_s).toString() == path; });
    shot(u"long-title"_s, 1200);
    go(u"allPages"_s, "All pages", "Pages");
    shot(u"all-pages"_s, 1000);
}

void Journey::settings()
{
    if (!moreMenu("Settings", u"more-menu"_s) || !waitFor([this] { return view() == u"settings"; })) {
        fallback(u"open the settings (top bar menu)"_s);
        m_app->navigate({ { u"view"_s, u"settings"_s } });
    }
    shot(u"settings"_s, 1000);
    const bool dark = m_app->settings()->themeMode() != u"light"; // ("system": dark offscreen)
    // A phone starts on the list of sections, a wide window on Appearance (or the section shown
    // last): the language is in General.
    if (narrow() && !clickName(u"settingsHomeRow-general"_s))
        fail(u"the settings' General section"_s);
    if (!narrow() && !clickText(QCoreApplication::translate("SettingsView", "General"), "SettingsView"))
        fail(u"the settings' General section"_s);
    if (!clickText(u"English"_s, "SettingsView"))
        fail(u"the language switch"_s);
    if (!waitFor([this] { return m_app->settings()->language() == u"en"; }))
        fail(u"switching to English"_s);
    shot(u"settings-english"_s, 900);
    // Now in English: the theme the run did not start with, in the Appearance section (wide
    // windows list the sections on the left; a phone goes back to its list of sections).
    if (narrow()) {
        m_app->back();
        if (!clickName(u"settingsHomeRow-appearance"_s))
            fail(u"the Appearance section"_s);
    } else if (!clickText(u"Appearance"_s, "SettingsView")) {
        fail(u"the Appearance section"_s);
    }
    if (!clickText(dark ? u"Light"_s : u"Dark"_s, "SettingsView"))
        fail(u"the theme switch"_s);
    shot(u"settings-theme"_s, 900);
    go(u"journals"_s, "Journals", "Journal");
    shot(u"journals-after-settings"_s, 1200);
}

int Journey::run()
{
    m_window = qobject_cast<QQuickWindow *>(m_engine->rootObjects().value(0));
    if (!m_window) {
        fail(u"the main window exists"_s);
        return m_failures;
    }
    QDir().mkpath(m_outDir);
    // --journey-theme light|dark: the theme a user chose (not --theme, which pins it for the
    // run: the settings step switches it).
    const QStringList args = QCoreApplication::arguments();
    if (const qsizetype i = args.indexOf(u"--journey-theme"_s); i >= 0 && i + 1 < args.size())
        m_app->settings()->setThemeMode(args.at(i + 1));
    m_window->requestActivate();
    waitFor([this] { return m_window->isActive(); }, 2000);

    if (args.contains(u"--journey-empty"_s)) {
        emptyNotebook();
        return m_failures;
    }
    onboarding();
    writeInToday();
    calendar();
    tasks();
    pageThroughLink();
    search();
    graph();
    sync();
    importExport();
    history();
    longTitles();
    settings();
    return m_failures;
}

void Journey::emptyNotebook()
{
    // A new, empty notebook in the suggested folder: what every view shows before the first note.
    if (!waitFor([this] { return m_app->status() == u"onboarding"; }, 20000)) {
        fail(u"onboarding shows"_s);
        return;
    }
    intro();
    if (!clickText(ui("OnboardingView", "Open notebook"))) {
        fallback(u"open an empty notebook"_s);
        m_app->openVault(m_app->defaultVaultPath());
    }
    if (!waitFor([this] { return m_app->status() == u"ready" && m_app->workspace()->ready(); }, 30000))
        fail(u"the empty notebook opens"_s);
    waitFor([this] { return today() != nullptr; }, 5000);
    shot(u"empty-journals"_s, 1500);
    go(u"calendar"_s, "Calendar", "Calendar");
    shot(u"empty-calendar"_s, 1000);
    go(u"tasks"_s, "Tasks", "Tasks");
    shot(u"empty-tasks"_s, 1000);
    go(u"allPages"_s, "All pages", "Pages");
    shot(u"empty-all-pages"_s, 1000);
    go(u"tags"_s, "Tags");
    shot(u"empty-tags"_s, 1000);
    go(u"graph"_s, "Graph");
    shot(u"empty-graph"_s, 1200);
    go(u"search"_s, "Search", "Search");
    if (const QQuickItem *focus = m_window->activeFocusItem(); !focus || !focus->inherits("QQuickTextInput"))
        click(findType("BSearchField"));
    type(u"żółw"_s);
    shot(u"empty-search"_s, 900);
    if (!moreMenu("Trash", QString(), "Notebook") || !waitFor([this] { return view() == u"trash"; })) {
        fallback(u"open the trash (top bar menu)"_s);
        m_app->navigate({ { u"view"_s, u"trash"_s } });
    }
    shot(u"empty-trash"_s, 900);
    // The first note: a click on today's prompt and a few words.
    go(u"journals"_s, "Journals", "Journal");
    if (!click(findText(ui("ContentJournalDay", "What's on today? Click to start writing."))))
        fail(u"today's prompt"_s);
    if (!editorHasKeyboard())
        fail(u"a click on today's prompt starts writing"_s);
    type(u"Pierwsza notatka — zażółć gęślą jaźń"_s);
    shot(u"empty-first-note"_s, 600);
    if (!waitFor([this] { return fileHas(todayPath(), u"Pierwsza notatka"_s); }, 3000))
        fail(u"the first note is saved"_s);
}

} // namespace

void startShellJourney(QQmlApplicationEngine *engine, AppController *app, const QString &outDir)
{
    QTimer::singleShot(0, app, [engine, app, outDir] {
        Journey journey(engine, app, outDir);
        const int failures = journey.run();
        std::fprintf(stderr, "journey: %d failure(s)\n", failures);
        QCoreApplication::exit(failures);
    });
}

} // namespace brulion::shell
