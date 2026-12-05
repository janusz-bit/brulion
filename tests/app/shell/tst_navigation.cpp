// Navigation of the shell: routes (normalisation, equality), the back/forward history and
// AppController's navigation (side panel, Android back, journals, notifications, renamed and
// deleted pages), its vault lifecycle, the command palette's commands and the switch "Start when
// you sign in" (over an Autostart on INI files).
#include "appcontroller.h"
#include "appsettings.h"
#include "codeprojects.h"
#include "autostart.h"
#include "commandmodel.h"
#include "demovault.h"
#include "navigation.h"
#include "olddocs.h"
#include "shortcutmap.h"
#include "traypopup.h"
#include "workspace.h"

#include "reminders/notifications.h"
#include "vault/vault.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJSEngine>
#include <QSet>
#include <QSettings>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QTimer>

using namespace Qt::StringLiterals;
using namespace brulion::shell;

namespace {

QVariantMap page(const QString &path)
{
    return { { u"view"_s, u"page"_s }, { u"path"_s, path } };
}

QVariantMap view(const QString &name)
{
    return { { u"view"_s, name } };
}

bool writeFile(const QString &file, const QByteArray &bytes)
{
    QDir().mkpath(QFileInfo(file).absolutePath());
    QFile f(file);
    return f.open(QIODevice::WriteOnly) && f.write(bytes) == bytes.size();
}

/// The platform's notifier as Android has it: the armed set rings while the app is closed.
class FakeSink : public brulion::NotificationSink {
public:
    QList<QList<brulion::ScheduledNotification>> scheduled;
    bool firesWhenClosed() const override { return true; }
    void schedule(const QList<brulion::ScheduledNotification> &list) override { scheduled.append(list); }
    void showNow(const brulion::ScheduledNotification &) override { }
    /// Titles of what is armed now.
    QStringList armed() const
    {
        QStringList out;
        if (!scheduled.isEmpty()) {
            for (const brulion::ScheduledNotification &n : scheduled.last())
                out.append(n.title);
        }
        return out;
    }
};

} // namespace

/// The first argument of every signal a spy recorded, as strings.
static QStringList strings(const QSignalSpy &spy)
{
    QStringList out;
    for (const QList<QVariant> &args : spy)
        out.append(args.value(0).toString());
    return out;
}

class TestNavigation : public QObject {
    Q_OBJECT

private:
    QTemporaryDir m_tmp;
    std::unique_ptr<AppController> makeApp(const QStringList &args = {})
    {
        AppController::Options o;
        o.settingsFile = m_tmp.filePath(u"settings-%1.ini"_s.arg(++m_counter));
        o.dataDir = m_tmp.filePath(u"data-%1"_s.arg(m_counter));
        o.arguments = args;
        auto app = std::make_unique<AppController>(o);
        app->setClock([] { return QDateTime(QDate(2026, 10, 14), QTime(10, 0)); });
        return app;
    }
    /// An app with an open vault (folder `name` in the temp dir).
    std::unique_ptr<AppController> openApp(const QString &name, const QStringList &args = {})
    {
        auto app = makeApp(args);
        app->start();
        if (app->status() == u"onboarding")
            app->openVault(m_tmp.filePath(name));
        [&] { QTRY_COMPARE(app->status(), u"ready"_s); }();
        return app;
    }
    int m_counter = 0;

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_tmp.isValid());
        // No desktop notification service in these tests (whatever the machine has): the
        // reminders integration then falls back to the tray, deterministically.
        qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/brulion-test-bus");
    }

    // ---- routes ---------------------------------------------------------------------------

    void normalizeRoute_data()
    {
        QTest::addColumn<QVariantMap>("input");
        QTest::addColumn<QVariantMap>("expected");
        QTest::newRow("unknown view") << view(u"nope"_s) << QVariantMap();
        QTest::newRow("no view") << QVariantMap{ { u"path"_s, u"a.md"_s } } << QVariantMap();
        QTest::newRow("home alias") << view(u"home"_s) << view(u"journals"_s);
        QTest::newRow("page without path") << view(u"page"_s) << QVariantMap();
        QTest::newRow("empty values dropped")
            << QVariantMap{ { u"view"_s, u"page"_s }, { u"path"_s, u"Żółw.md"_s }, { u"blockId"_s, QString() } }
            << page(u"Żółw.md"_s);
        QTest::newRow("line as int")
            << QVariantMap{ { u"view"_s, u"page"_s }, { u"path"_s, u"a.md"_s }, { u"line"_s, 4.0 } }
            << QVariantMap{ { u"view"_s, u"page"_s }, { u"path"_s, u"a.md"_s }, { u"line"_s, 4 } };
        QTest::newRow("negative line dropped")
            << QVariantMap{ { u"view"_s, u"page"_s }, { u"path"_s, u"a.md"_s }, { u"line"_s, -1 } } << page(u"a.md"_s);
        QTest::newRow("journal date")
            << QVariantMap{ { u"view"_s, u"journal"_s }, { u"date"_s, u"2026-10-14"_s } }
            << QVariantMap{ { u"view"_s, u"journal"_s }, { u"date"_s, u"2026-10-14"_s } };
        QTest::newRow("journal bad date") << QVariantMap{ { u"view"_s, u"journal"_s }, { u"date"_s, u"14.10.2026"_s } }
                                          << QVariantMap();
        QTest::newRow("tag without tag") << view(u"tag"_s) << view(u"tags"_s);
        QTest::newRow("extra keys kept")
            << QVariantMap{ { u"view"_s, u"settings"_s }, { u"section"_s, u"editor"_s } }
            << QVariantMap{ { u"view"_s, u"settings"_s }, { u"section"_s, u"editor"_s } };
    }
    void normalizeRoute()
    {
        QFETCH(QVariantMap, input);
        QFETCH(QVariantMap, expected);
        QCOMPARE(brulion::shell::normalizeRoute(input), expected);
    }

    void sameRoute()
    {
        QVERIFY(brulion::shell::sameRoute(page(u"a.md"_s), page(u"a.md"_s)));
        QVERIFY(!brulion::shell::sameRoute(page(u"a.md"_s), page(u"b.md"_s)));
        // QML passes numbers as double.
        QVariantMap a = page(u"a.md"_s), b = page(u"a.md"_s);
        a.insert(u"line"_s, 3);
        b.insert(u"line"_s, 3.0);
        QVERIFY(brulion::shell::sameRoute(a, b));
        b.insert(u"line"_s, 4);
        QVERIFY(!brulion::shell::sameRoute(a, b));
    }

    void historyBackForward()
    {
        RouteHistory h;
        QCOMPARE(h.current(), view(u"journals"_s));
        QVERIFY(!h.canGoBack());
        QVERIFY(h.navigate(page(u"a.md"_s)));
        QVERIFY(h.navigate(page(u"b.md"_s)));
        QVERIFY(!h.navigate(page(u"b.md"_s))); // same route: no new entry
        QVERIFY(!h.navigate(view(u"bogus"_s)));
        QCOMPARE(h.backDepth(), 2);
        QVERIFY(h.back());
        QCOMPARE(h.current(), page(u"a.md"_s));
        QVERIFY(h.canGoForward());
        QVERIFY(h.back());
        QCOMPARE(h.current(), view(u"journals"_s));
        QVERIFY(!h.back());
        QVERIFY(h.forward());
        QVERIFY(h.forward());
        QCOMPARE(h.current(), page(u"b.md"_s));
        QVERIFY(!h.forward());
        // Navigating after going back drops the forward entries.
        h.back();
        QVERIFY(h.navigate(view(u"tasks"_s)));
        QVERIFY(!h.canGoForward());
        QCOMPARE(h.backDepth(), 2);
    }

    void historyReplaceAndReset()
    {
        RouteHistory h;
        h.navigate(page(u"a.md"_s));
        QVariantMap withLine = page(u"a.md"_s);
        withLine.insert(u"line"_s, 7);
        QVERIFY(h.replace(withLine));
        QCOMPARE(h.current().value(u"line"_s).toInt(), 7);
        QCOMPARE(h.backDepth(), 1);
        QVERIFY(!h.replace(view(u"x"_s)));
        h.reset();
        QCOMPARE(h.current(), view(u"journals"_s));
        QCOMPARE(h.backDepth(), 0);
    }

    void historyDepthIsBounded()
    {
        RouteHistory h;
        for (int i = 0; i < RouteHistory::MaxDepth + 30; ++i)
            h.navigate(page(u"p%1.md"_s.arg(i)));
        QCOMPARE(h.backDepth(), RouteHistory::MaxDepth);
    }

    void historyRemoveIf()
    {
        RouteHistory h;
        h.navigate(page(u"a.md"_s));
        h.navigate(page(u"gone.md"_s));
        h.navigate(page(u"a.md"_s));
        h.navigate(page(u"gone.md"_s));
        const bool changed = h.removeIf([](const QVariantMap &r) { return r.value(u"path"_s).toString() == u"gone.md"; });
        QVERIFY(changed);
        // The previous page became current; the duplicates "a.md, a.md" collapsed.
        QCOMPARE(h.current(), page(u"a.md"_s));
        QCOMPARE(h.backDepth(), 1);
        QVERIFY(h.back());
        QCOMPARE(h.current(), view(u"journals"_s));
        // Nothing left: home.
        RouteHistory single;
        single.navigate(page(u"gone.md"_s));
        single.back();
        single.forward();
        QVERIFY(single.removeIf([](const QVariantMap &r) { return r.value(u"path"_s).toString() == u"gone.md"; }));
        QCOMPARE(single.current(), view(u"journals"_s));
        QCOMPARE(single.backDepth(), 0);
        QVERIFY(!single.removeIf([](const QVariantMap &) { return false; }));
    }

    // ---- AppController ----------------------------------------------------------------------

    void bootWithoutVaultShowsOnboarding()
    {
        auto app = makeApp();
        QCOMPARE(app->status(), u"boot"_s);
        app->start();
        QCOMPARE(app->status(), u"onboarding"_s);
        app->start(); // only once
        QCOMPARE(app->status(), u"onboarding"_s);
    }

    void openVaultRemembersIt()
    {
        auto app = makeApp();
        app->start();
        QSignalSpy status(app.get(), &AppController::statusChanged);
        const QString path = m_tmp.filePath(u"Mój notatnik"_s);
        app->openVault(path);
        QCOMPARE(app->status(), u"loading"_s);
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(app->workspace()->isOpen());
        QCOMPARE(app->workspace()->rootPath(), QDir(path).absolutePath());
        QCOMPARE(app->settings()->currentVault(), QDir::cleanPath(path));
        QCOMPARE(app->settings()->recentVaults().first().toMap().value(u"name"_s).toString(), u"Mój notatnik"_s);
        QCOMPARE(app->currentView(), u"journals"_s);
        QVERIFY(app->atHome());
        QVERIFY(app->deviceStatePath(path).startsWith(app->dataDir() + u"/vaults/"_s));

        // A second controller on the same settings reopens it at start().
        AppController::Options o;
        o.settingsFile = app->settings()->fileName();
        o.dataDir = app->dataDir();
        app.reset();
        AppController again(o);
        again.start();
        QCOMPARE(again.status(), u"loading"_s);
        QTRY_COMPARE(again.status(), u"ready"_s);
        QCOMPARE(again.workspace()->name(), u"Mój notatnik"_s);
    }

    // The intro (IntroView) on the first start only; --onboarding skips it, --intro forces it;
    // "Run the intro again" starts it over and closes the notebook.
    void introOnTheFirstStart()
    {
        auto app = makeApp();
        QVERIFY(app->introPending());
        app->start();
        QCOMPARE(app->status(), u"onboarding"_s);
        QSignalSpy pending(app.get(), &AppController::introPendingChanged);
        app->finishIntro();
        QVERIFY(!app->introPending());
        QVERIFY(app->settings()->introDone());
        QVERIFY(pending.size() >= 1);
        QCOMPARE(app->status(), u"onboarding"_s); // the notebook is chosen next

        app->openVault(m_tmp.filePath(u"Notatnik po wstępie"_s));
        QTRY_COMPARE(app->status(), u"ready"_s);
        app->restartIntro();
        QVERIFY(app->introPending());
        QVERIFY(!app->settings()->introDone());
        QCOMPARE(app->status(), u"onboarding"_s);
        QTRY_VERIFY(!app->workspace()->isOpen());

        QVERIFY(!makeApp({u"--onboarding"_s})->introPending());
        auto forced = makeApp({u"--intro"_s});
        forced->settings()->setIntroDone(true);
        QVERIFY(forced->introPending());
        forced->finishIntro();
        QVERIFY(!forced->introPending());
    }

    // The intro's settings for the first notebook go to a new, empty notebook once — never to one
    // in use, the sample notebook or a later one.
    void introNotebookSettings()
    {
        const QVariantMap chosen{{u"journalMode"_s, u"document"_s},
                                 {u"pageMode"_s, u"outline"_s},
                                 {u"weekStartsOn"_s, 7},
                                 {u"defaultReminderTime"_s, u"07:30"_s},
                                 {u"journalFileFormat"_s, u"dd.MM.yyyy"_s}};
        {
            auto app = makeApp();
            app->settings()->setNewNotebookConfig(chosen);
            app->openVault(m_tmp.filePath(u"Nowy zeszyt Łucji"_s));
            QTRY_COMPARE(app->status(), u"ready"_s);
            const brulion::VaultConfig &c = app->workspace()->vault()->config();
            QCOMPARE(c.journalMode, brulion::NoteMode::Document);
            QCOMPARE(c.pageMode, brulion::NoteMode::Outline);
            QCOMPARE(c.weekStartsOn, Qt::Sunday);
            QCOMPARE(c.defaultReminderTime, QTime(7, 30));
            QCOMPARE(c.journalFileFormat, u"dd.MM.yyyy"_s);
            QVERIFY(QFileInfo::exists(m_tmp.filePath(u"Nowy zeszyt Łucji/.brulion/config.json"_s)));
            QVERIFY(app->settings()->newNotebookConfig().isEmpty());
            // The next new notebook gets the defaults.
            app->openVault(m_tmp.filePath(u"Drugi zeszyt"_s));
            QTRY_COMPARE(app->workspace()->name(), u"Drugi zeszyt"_s);
            QTRY_COMPARE(app->status(), u"ready"_s);
            QCOMPARE(app->workspace()->vault()->config().journalMode, brulion::VaultConfig().journalMode);
        }
        {
            // A notebook in use (it has notes) keeps its settings; the choice is dropped.
            const QString used = m_tmp.filePath(u"Używany"_s);
            QVERIFY(QDir().mkpath(used));
            QFile note(used + u"/Zakupy.md"_s);
            QVERIFY(note.open(QIODevice::WriteOnly));
            note.write("- mleko\n");
            note.close();
            auto app = makeApp();
            app->settings()->setNewNotebookConfig(chosen);
            app->openVault(used);
            QTRY_COMPARE(app->status(), u"ready"_s);
            QCOMPARE(app->workspace()->vault()->config().journalMode, brulion::VaultConfig().journalMode);
            QVERIFY(!QFileInfo::exists(used + u"/.brulion/config.json"_s));
            QVERIFY(app->settings()->newNotebookConfig().isEmpty());
        }
        {
            // The sample notebook does not take it either, and leaves it for the user's own.
            auto app = makeApp();
            app->settings()->setNewNotebookConfig(chosen);
            app->openDemoVault();
            QTRY_COMPARE(app->status(), u"ready"_s);
            QCOMPARE(app->settings()->newNotebookConfig(), chosen);
        }
    }

    void missingVaultFolderIsNotRecreated()
    {
        auto app = makeApp();
        const QString path = m_tmp.filePath(u"usunięty"_s);
        app->settings()->addRecentVault(path); // current, but the folder does not exist
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        app->start();
        QCOMPARE(app->status(), u"onboarding"_s);
        QCOMPARE(toasts.size(), 1);
        QVERIFY(!QFileInfo::exists(path));
    }

    void openVaultOnAFileFails()
    {
        auto app = makeApp();
        QFile file(m_tmp.filePath(u"plik.txt"_s));
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        app->openVault(file.fileName());
        QTRY_COMPARE(app->status(), u"error"_s);
        QVERIFY(!app->errorString().isEmpty());
        app->showOnboarding();
        QCOMPARE(app->status(), u"onboarding"_s);
    }

    void navigateBackForward()
    {
        auto app = openApp(u"nav"_s);
        QSignalSpy routeSpy(app.get(), &AppController::currentRouteChanged);
        app->navigate(view(u"tasks"_s));
        QCOMPARE(app->currentView(), u"tasks"_s);
        QVERIFY(app->canGoBack());
        QVERIFY(!app->atHome());
        app->navigate(view(u"tasks"_s)); // no duplicate
        app->navigate(view(u"nonsense"_s)); // ignored
        QCOMPARE(routeSpy.size(), 1);
        // A tag opens the page it names (a nested tag: a page in a folder, created when written);
        // the tag overview is a route of its own.
        app->openTag(u"#projekt/dom"_s);
        QCOMPARE(app->currentView(), u"page"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"projekt/dom.md"_s);
        app->navigate({{u"view"_s, u"tag"_s}, {u"tag"_s, u"projekt/dom"_s}});
        QCOMPARE(app->currentView(), u"tag"_s);
        QCOMPARE(app->currentRoute().value(u"tag"_s).toString(), u"projekt/dom"_s);
        app->search(u"żółw"_s);
        QCOMPARE(app->currentRoute().value(u"query"_s).toString(), u"żółw"_s);
        QVERIFY(app->back());
        QCOMPARE(app->currentView(), u"tag"_s);
        QVERIFY(app->back());
        QCOMPARE(app->currentView(), u"page"_s);
        QVERIFY(app->forward());
        QVERIFY(app->forward());
        QCOMPARE(app->currentView(), u"search"_s);
        app->goHome();
        QVERIFY(app->atHome());
        QVERIFY(app->canGoBack());
    }

    void replaceRouteKeepsHistory()
    {
        auto app = openApp(u"replace"_s);
        app->openPage(u"a.md"_s);
        QVariantMap r = page(u"a.md"_s);
        r.insert(u"line"_s, 12);
        app->replaceRoute(r);
        QCOMPARE(app->currentRoute().value(u"line"_s).toInt(), 12);
        QVERIFY(app->back());
        QVERIFY(app->atHome());
    }

    void androidBackKey()
    {
        auto app = openApp(u"back"_s);
        QVERIFY(!app->handleBackKey()); // home: the app may close
        app->navigate(view(u"calendar"_s));
        QVERIFY(app->handleBackKey());
        QVERIFY(app->atHome());
        // Not home but nothing to go back to (e.g. the start route was not home).
        auto other = openApp(u"back2"_s, { u"--route"_s, u"settings"_s });
        QCOMPARE(other->currentView(), u"settings"_s);
        QVERIFY(other->handleBackKey());
        QVERIFY(other->atHome());
    }

    void sidePanel()
    {
        auto app = openApp(u"side"_s);
        QSignalSpy side(app.get(), &AppController::sidePanelRouteChanged);
        app->setSidePanelAllowed(true);
        app->openPage(u"b.md"_s, -1, true);
        QCOMPARE(app->sidePanelRoute(), page(u"b.md"_s));
        QVERIFY(app->sidePanelVisible());
        QVERIFY(app->atHome()); // main view untouched
        QCOMPARE(side.size(), 1);
        app->clearSidePanelRoute();
        QVERIFY(app->sidePanelRoute().isEmpty());
        // A narrow window has no side panel: the route opens in the main view.
        app->setSidePanelAllowed(false);
        app->openPage(u"c.md"_s, 3, true);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"c.md"_s);
        QCOMPARE(app->currentRoute().value(u"line"_s).toInt(), 3);
    }

    void journalsAndRecentPages()
    {
        auto app = openApp(u"journals"_s);
        app->openToday();
        QCOMPARE(app->currentView(), u"journal"_s);
        QCOMPARE(app->currentRoute().value(u"date"_s).toString(), u"2026-10-14"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"journals/2026-10-14.md"_s);
        // Opening a day never creates its note (the editor does, with the first change).
        QVERIFY(!app->workspace()->exists(u"journals/2026-10-14.md"_s));
        QCOMPARE(app->today(-1), u"2026-10-13"_s);
        app->openJournal(u"bad"_s);
        QCOMPARE(app->currentRoute().value(u"date"_s).toString(), u"2026-10-14"_s);
        app->openJournal(u"2026-10-10"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"journals/2026-10-10.md"_s);
        QVERIFY(!app->workspace()->exists(u"journals/2026-10-10.md"_s));
        // A day with a note under another name opens that note.
        QVERIFY(app->workspace()->writeFile(u"journals/2026_10_09.md"_s, u"- z Logseqa\n"_s));
        app->openJournal(u"2026-10-09"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"journals/2026_10_09.md"_s);

        const QString p = app->workspace()->createPage(u"Notatka"_s);
        app->openPage(p);
        QCOMPARE(app->workspace()->recentPages().first().toMap().value(u"path"_s).toString(), p);
    }

    void followsRenamedAndDeletedPages()
    {
        auto app = openApp(u"rename"_s);
        Workspace *ws = app->workspace();
        const QString a = ws->createPage(u"Stara nazwa"_s);
        const QString b = ws->createPage(u"Inna"_s);
        app->openPage(b);
        app->openPage(a);
        app->openPage(a, -1, true); // also pinned in the side panel
        const QString renamed = ws->renamePage(a, u"Nowa nazwa"_s);
        QCOMPARE(renamed, u"Nowa nazwa.md"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), renamed);
        QCOMPARE(app->sidePanelRoute().value(u"path"_s).toString(), renamed);

        QVERIFY(!ws->deletePage(renamed).isEmpty());
        // The deleted page left the history: back at the previous page.
        QCOMPARE(app->currentRoute(), page(b));
        QVERIFY(app->sidePanelRoute().isEmpty());
        QVERIFY(app->back());
        QVERIFY(app->atHome());
        QVERIFY(!app->canGoBack());
    }

    // A folder renamed or moved: its All pages and search routes (and the pages in it) follow,
    // back and forward included; other folders' routes stay.
    void followsRenamedFolders()
    {
        auto app = openApp(u"folders"_s);
        Workspace *ws = app->workspace();
        const QString dom = ws->createPage(u"Projekty/Dom"_s);
        QCOMPARE(dom, u"Projekty/Dom.md"_s);
        QVERIFY(!ws->createFolder(u"Projekty/Puste"_s).isEmpty());
        QVERIFY(!ws->createFolder(u"Projektyzm"_s).isEmpty());
        app->navigate({{u"view"_s, u"allPages"_s}, {u"path"_s, u"Projektyzm"_s}});
        app->navigate({{u"view"_s, u"allPages"_s}, {u"path"_s, u"Projekty/Puste"_s}});
        app->navigate({{u"view"_s, u"search"_s}, {u"query"_s, u"dom"_s}, {u"folder"_s, u"Projekty"_s}});
        app->openPage(dom);
        app->navigate({{u"view"_s, u"allPages"_s}, {u"path"_s, u"Projekty"_s}});
        app->navigate({{u"view"_s, u"search"_s}, {u"folder"_s, u"Projekty"_s}}, true); // the side panel
        QCOMPARE(ws->movePath(u"Projekty"_s, u"Archiwum"_s), u"Archiwum/Projekty"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Archiwum/Projekty"_s);
        QCOMPARE(app->sidePanelRoute().value(u"folder"_s).toString(), u"Archiwum/Projekty"_s);
        QVERIFY(app->back());
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Archiwum/Projekty/Dom.md"_s);
        QVERIFY(app->back());
        QCOMPARE(app->currentRoute().value(u"folder"_s).toString(), u"Archiwum/Projekty"_s);
        QCOMPARE(app->currentRoute().value(u"query"_s).toString(), u"dom"_s);
        QVERIFY(app->back());
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Archiwum/Projekty/Puste"_s);
        QVERIFY(app->back());
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Projektyzm"_s); // only a prefix: stays
        // Renamed in place, the same.
        QVERIFY(app->forward());
        QCOMPARE(ws->renameFolder(u"Archiwum/Projekty/Puste"_s, u"Pełne"_s), u"Archiwum/Projekty/Pełne"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Archiwum/Projekty/Pełne"_s);
    }

    void notificationBeforeReady()
    {
        const QString vault = m_tmp.filePath(u"notify"_s);
        QDir().mkpath(vault);
        QFile f(vault + u"/Przypomnienia.md"_s);
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write("- Zadzwonić ⏰ 2026-10-15 09:00\n");
        f.close();
        auto app = makeApp({ u"--vault"_s, vault });
        QSignalSpy show(app.get(), &AppController::showWindowRequested);
        app->openNotification(u"Przypomnienia.md"_s, 0);
        QCOMPARE(show.size(), 1);
        app->start();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Przypomnienia.md"_s);
        QCOMPARE(app->currentRoute().value(u"line"_s).toInt(), 0);
        // A note that disappeared: a warning instead of an empty page.
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        app->openNotification(u"Nie ma.md"_s, 2);
        QCOMPARE(toasts.size(), 1);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), u"Przypomnienia.md"_s);
    }

    // A conversation's notification (its click, the toast's Open): an agent's thread of a project
    // opens in Code mode (docs/CODE.md), any other conversation in the AI chat.
    void notificationOpensThreadInCodeMode()
    {
        auto app = openApp(u"powiadomienia-wątków"_s);
        const QString folder = m_tmp.filePath(u"Projekt żółwia"_s);
        QVERIFY(QDir().mkpath(folder));
        const QString id = app->workspace()->projects()->add(folder);
        QVERIFY(!id.isEmpty());
        const QString thread = u"AI/2026-12-04 Popraw dodawanie.md"_s;
        const QString talk = u"AI/2026-12-04 Zakupy.md"_s;
        app->workspace()->writeFile(thread, u"---\ntasks: ignore\npartner: nikt/rozmowa\nproject: "_s + id
                                                + u"\n---\n- 🧑 Popraw dodawanie\n- 🤖 Gotowe: add dodaje.\n"_s);
        app->workspace()->writeFile(talk, u"---\ntasks: ignore\n---\n- 🧑 Co kupić?\n- 🤖 Mleko i chleb.\n"_s);
        app->openNotification(thread, -1);
        QCOMPARE(app->currentRoute().value(u"view"_s).toString(), u"code"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), thread);
        QCOMPARE(app->settings()->appMode(), u"code"_s);
        app->openNotification(talk, -1);
        QCOMPARE(app->currentRoute().value(u"view"_s).toString(), u"chat"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), talk);
        QCOMPARE(app->settings()->appMode(), u"notes"_s);
    }

    // Agenci (the rail's Agents, Code mode) opens where it was left: the thread shown there last,
    // else a new thread (CodeView: the last project used, else the first) — never the thread of a
    // page gone since (docs/CODE.md "Agenci opens where it was left").
    void agentsOpenTheLastThread()
    {
        auto app = openApp(u"agenci-ostatni"_s);
        const QString folder = m_tmp.filePath(u"Spiżarnia"_s);
        QVERIFY(QDir().mkpath(folder));
        const QString id = app->workspace()->projects()->add(folder);
        QVERIFY(!id.isEmpty());
        QCOMPARE(app->agentsHome(), (QVariantMap{{u"view"_s, u"code"_s}})); // (nothing shown yet)
        // The new look's main action names where a new thread starts: the project, never "No
        // project" (the scratch place, last in the list), Notes without a project.
        app->settings()->setNewLook(true);
        app->navigate({{u"view"_s, u"code"_s}});
        QCOMPARE(app->commands()->newThreadProject(app->currentRoute()), id);
        app->workspace()->projects()->remove(id);
        QCOMPARE(app->commands()->newThreadProject(app->currentRoute()), CodeProjects::NotesId.toString());
        QVERIFY(!app->workspace()->projects()->add(folder).isEmpty());
        app->navigate({{u"view"_s, u"journals"_s}});
        app->settings()->setNewLook(false);
        const QString thread = u"AI/2026-12-04 Dodaj łyżki.md"_s;
        app->workspace()->writeFile(thread, u"---\ntasks: ignore\npartner: nikt/rozmowa\nproject: "_s + id
                                                + u"\n---\n- 🧑 Dodaj łyżki stołowe\n- 🤖 Gotowe.\n"_s);
        app->settings()->setAppMode(u"code"_s);
        QCOMPARE(app->currentRoute(), (QVariantMap{{u"view"_s, u"code"_s}}));
        app->navigate({{u"view"_s, u"code"_s}, {u"path"_s, thread}});
        QCOMPARE(app->settings()->value(u"code/lastThread"_s).toString(), thread);
        // Away to the notes and back by the mode (the rail's Agents): the thread again.
        app->navigate({{u"view"_s, u"journals"_s}});
        QCOMPARE(app->settings()->appMode(), u"notes"_s);
        app->settings()->setAppMode(u"code"_s);
        QCOMPARE(app->currentRoute().value(u"view"_s).toString(), u"code"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), thread);
        // A new thread shown does not forget it; its page gone: a new thread.
        app->navigate({{u"view"_s, u"code"_s}, {u"new"_s, true}, {u"project"_s, id}});
        QCOMPARE(app->settings()->value(u"code/lastThread"_s).toString(), thread);
        QVERIFY(!app->workspace()->deletePage(thread).isEmpty());
        QCOMPARE(app->agentsHome(), (QVariantMap{{u"view"_s, u"code"_s}}));
    }

    void demoVaultOpensTheGuide_data()
    {
        QTest::addColumn<QStringList>("args");
        QTest::addColumn<QString>("language"); // the setting
        QTest::addColumn<QString>("folder");
        QTest::addColumn<QString>("welcome");
        QTest::addColumn<QString>("project");
        // English first; Polish when the setting or this run's --locale says so.
        QTest::newRow("default") << QStringList{u"--demo"_s} << QString() << u"Sample notebook"_s
                                 << u"Welcome to Brulion.md"_s << u"Projects/Home renovation.md"_s;
        QTest::newRow("setting pl") << QStringList{u"--demo"_s} << u"pl"_s << u"Przykładowy brulion"_s
                                    << u"Witaj w Brulionie.md"_s << u"Projekty/Remont mieszkania.md"_s;
        QTest::newRow("--locale pl") << QStringList{u"--demo"_s, u"--locale"_s, u"pl"_s} << QString()
                                     << u"Przykładowy brulion"_s << u"Witaj w Brulionie.md"_s
                                     << u"Projekty/Remont mieszkania.md"_s;
        QTest::newRow("--sample-language pl") << QStringList{u"--demo"_s, u"--locale"_s, u"en"_s,
                                                             u"--sample-language"_s, u"pl"_s}
                                              << QString() << u"Przykładowy brulion"_s
                                              << u"Witaj w Brulionie.md"_s << u"Projekty/Remont mieszkania.md"_s;
    }

    void demoVaultOpensTheGuide()
    {
        QFETCH(QStringList, args);
        QFETCH(QString, language);
        QFETCH(QString, folder);
        QFETCH(QString, welcome);
        QFETCH(QString, project);
        auto app = makeApp(args);
        if (!language.isEmpty())
            app->settings()->setLanguage(language);
        app->start();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->workspace()->rootPath(), app->demoVaultPath());
        QCOMPARE(QFileInfo(app->demoVaultPath()).fileName(), folder);
        QCOMPARE(app->currentRoute(), page(welcome));
        QVERIFY(app->workspace()->exists(u"journals/2026-10-14.md"_s));
        QVERIFY(app->workspace()->exists(project));
    }

    void notebooksFollowTheLanguage()
    {
        // The sample and documentation notebooks of the language chosen now, each in its own
        // folder: the Polish ones stay Polish (and still the documentation) after a switch to
        // English, and the other way round.
        auto app = makeApp({u"--locale"_s, u"en"_s});
        QCOMPARE(app->notebooksLanguage(), u"en"_s); // --locale of this run
        // The setting changed: it counts from now on, as for the translation.
        app->settings()->setLanguage(u"pl"_s);
        QCOMPARE(app->notebooksLanguage(), u"pl"_s);
        app->start();
        app->openVault(m_tmp.filePath(u"moje-jezyki"_s));
        QTRY_COMPARE(app->status(), u"ready"_s);
        const QString mine = app->workspace()->rootPath();
        const QString data = app->dataDir();
        QCOMPARE(app->docsVaultPath(), QDir::cleanPath(data + u"/Dokumentacja Brulionu"_s));
        QCOMPARE(app->demoVaultPath(), QDir::cleanPath(data + u"/Przykładowy brulion"_s));
        app->openDocsVault();
        QTRY_VERIFY(app->inDocsVault() && app->status() == u"ready");
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), docsWelcomePage(u"pl"));
        const QString polishDocs = app->workspace()->rootPath();

        // Switched to English while reading the Polish documentation: the paths follow, the open
        // notebook is still the documentation.
        QSignalSpy paths(app.get(), &AppController::notebookPathsChanged);
        app->settings()->setLanguage(u"en"_s);
        QCOMPARE(paths.size(), 1);
        QCOMPARE(app->notebooksLanguage(), u"en"_s);
        QCOMPARE(app->docsVaultPath(), QDir::cleanPath(data + u"/Brulion Documentation"_s));
        QCOMPARE(app->demoVaultPath(), QDir::cleanPath(data + u"/Sample notebook"_s));
        QVERIFY(app->inDocsVault());
        QCOMPARE(app->lastUserVault(), mine);

        // Back to the user's notebook, then the English documentation: its own folder and pages.
        app->toggleDocsVault();
        QTRY_VERIFY(!app->inDocsVault() && app->status() == u"ready");
        QCOMPARE(app->workspace()->rootPath(), mine);
        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault() && app->status() == u"ready");
        QCOMPARE(app->workspace()->rootPath(), QDir(app->docsVaultPath()).absolutePath());
        QVERIFY(app->workspace()->rootPath() != polishDocs);
        for (const DemoFile &f : docsVaultFiles(u"en"))
            QVERIFY2(app->workspace()->exists(f.path), qPrintable(f.path));
        if (!docsVaultFiles(u"en").isEmpty())
            QCOMPARE(app->currentRoute().value(u"path"_s).toString(), docsWelcomePage(u"en"));
        // Opening the Polish one again (e.g. the app was quit in it) updates it with Polish pages.
        app->openVault(polishDocs);
        QTRY_VERIFY(app->inDocsVault() && app->status() == u"ready" && app->workspace()->rootPath() == polishDocs);
        for (const DemoFile &f : docsVaultFiles(u"pl"))
            QCOMPARE(app->workspace()->readFile(f.path), f.content);
        // Neither is ever a recent notebook.
        for (const QVariant &v : app->settings()->recentVaults())
            QCOMPARE(v.toMap().value(u"path"_s).toString(), mine);
        app->toggleDocsVault();
        QTRY_VERIFY(!app->inDocsVault() && app->status() == u"ready");

        // The sample notebook: English now, the Polish folder's notes untouched.
        app->openDemoVault();
        QTRY_VERIFY(app->status() == u"ready" && app->workspace()->rootPath() == app->demoVaultPath());
        QCOMPARE(app->currentRoute(), page(u"Welcome to Brulion.md"_s));
        app->settings()->setLanguage(u"pl"_s);
        app->openDemoVault();
        QTRY_VERIFY(app->status() == u"ready" && app->workspace()->rootPath() == app->demoVaultPath());
        QCOMPARE(QFileInfo(app->workspace()->rootPath()).fileName(), u"Przykładowy brulion"_s);
        QCOMPARE(app->currentRoute(), page(u"Witaj w Brulionie.md"_s));
        QVERIFY(!app->workspace()->exists(u"Welcome to Brulion.md"_s));
    }

    void closeVault()
    {
        auto app = openApp(u"close"_s);
        app->navigate(view(u"tasks"_s));
        app->closeVault();
        QCOMPARE(app->status(), u"onboarding"_s);
        QTRY_VERIFY(!app->workspace()->isOpen());
        QVERIFY(app->settings()->currentVault().isEmpty());
        QVERIFY(app->atHome());
        QVERIFY(!app->canGoBack());
    }

    void closeVaultLetsEditorsSaveFirst()
    {
        // The shell (and the editors in it) is unloaded when the status changes; QML deletes it
        // later. An editor saves its last keystrokes when it is destroyed — into the vault that
        // must still be open then.
        auto app = openApp(u"close-save"_s);
        Workspace *ws = app->workspace();
        const QString root = ws->rootPath();
        auto *editor = new QObject;
        QObject::connect(editor, &QObject::destroyed, ws,
                         [ws] { ws->write(u"Niezapisane.md"_s, u"- ostatnie słowa, zażółć\n"_s); });
        QObject::connect(app.get(), &AppController::statusChanged, editor, [&app, editor] {
            if (app->status() != u"ready")
                editor->deleteLater();
        });
        // As from a click (the "Open another…" button lives in the shell being unloaded).
        QTimer::singleShot(0, app.get(), [&app] { app->closeVault(); });
        QTRY_COMPARE(app->status(), u"onboarding"_s);
        QTRY_VERIFY(!ws->isOpen());
        QFile saved(root + u"/Niezapisane.md"_s);
        QVERIFY(saved.open(QIODevice::ReadOnly));
        QCOMPARE(QString::fromUtf8(saved.readAll()), u"- ostatnie słowa, zażółć\n"_s);

        // Opening another vault right away still ends with that vault open.
        app->openVault(m_tmp.filePath(u"close-save-2"_s));
        QTRY_COMPARE(app->status(), u"ready"_s);
        QTest::qWait(10);
        QVERIFY(ws->isOpen());
        QCOMPARE(ws->name(), u"close-save-2"_s);
    }

    void closeThenOpenImmediately()
    {
        auto app = openApp(u"close-open"_s);
        app->closeVault();
        app->openVault(m_tmp.filePath(u"close-open-2"_s));
        QTRY_COMPARE(app->status(), u"ready"_s);
        QTest::qWait(10);
        QVERIFY(app->workspace()->isOpen());
        QCOMPARE(app->workspace()->name(), u"close-open-2"_s);
    }

    void retryOpensTheFailedVault()
    {
        // "Try again" on the error screen retries the notebook that failed, not the last good one.
        auto app = openApp(u"good"_s);
        const QString good = app->workspace()->rootPath();
        const QString path = m_tmp.filePath(u"na razie plik"_s);
        QFile file(path);
        QVERIFY(file.open(QIODevice::WriteOnly));
        file.close();
        app->closeVault();
        app->openVault(path);
        QTRY_COMPARE(app->status(), u"error"_s);
        QCOMPARE(app->failedVaultPath(), QDir::cleanPath(path));
        QVERIFY(QFile::remove(path)); // the user fixed it (e.g. mounted the card)
        app->retryOpenVault();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->workspace()->rootPath(), QDir(path).absolutePath());
        QVERIFY(app->workspace()->rootPath() != good);
        QVERIFY(app->failedVaultPath().isEmpty());
    }

    void startRouteIsSetBeforeReady()
    {
        // The shell is built when the status becomes "ready": it must see the first route then,
        // not build the home view and replace it a moment later.
        auto app = makeApp({ u"--demo"_s });
        QVariantMap routeWhenReady;
        QObject::connect(app.get(), &AppController::statusChanged, app.get(), [&] {
            if (app->status() == u"ready")
                routeWhenReady = app->currentRoute();
        });
        app->start();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(routeWhenReady, page(u"Welcome to Brulion.md"_s));
    }

    void testNotificationHandler()
    {
        auto app = makeApp();
        // The reminders integration delivers it through the platform's notifier; without a
        // notification service the desktop shows it in the tray, and without a tray it says
        // why nothing appears.
        QSignalSpy shown(app.get(), &AppController::notificationRequested);
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        app->sendTestNotification();
        QCOMPARE(shown.size(), 0);
        QCOMPARE(toasts.size(), 1);
        QCOMPARE(toasts.first().at(1).toString(), u"warning"_s);
        app->setTrayAvailable(true);
        app->sendTestNotification();
        QTRY_COMPARE(shown.size(), 1);
        QCOMPARE(shown.first().at(1).toString(), u"Reminders work. This is how they will look."_s);
        // With one, the integration delivers it (on Android it must add it to the armed set,
        // which a separate scheduleReminders() call would replace).
        QStringList titles;
        app->setTestNotificationHandler([&](const QString &title, const QString &body) {
            QVERIFY(!body.isEmpty());
            titles.append(title);
        });
        app->sendTestNotification();
        QCOMPARE(titles.size(), 1);
        QCOMPARE(shown.size(), 1);
    }

    void captureAndSync()
    {
        auto app = openApp(u"capture"_s);
        QSignalSpy ui(app.get(), &AppController::uiActionRequested);
        app->quickCapture();
        QCOMPARE(ui.size(), 1);
        QCOMPARE(ui.first().first().toString(), u"capture"_s);
        QVERIFY(app->capture(u"Kupić mleko"_s));
        QVERIFY(app->workspace()->readFile(u"journals/2026-10-14.md"_s).contains(u"- Kupić mleko\n"_s));
        QVERIFY(!app->capture(u"   "_s));

        QSignalSpy sync(app.get(), &AppController::syncRequested);
        app->requestSync(); // nothing configured
        QCOMPARE(sync.size(), 0);
        app->setSyncAvailable(true);
        app->requestSync();
        QCOMPARE(sync.size(), 1);
    }

    void launcherActionsWaitForTheVault()
    {
        // A second launch with --capture / --today while the notebook is still opening: both
        // happen once it is ready instead of being lost ("open a notebook first").
        const QString vault = m_tmp.filePath(u"wait-ready"_s);
        QDir().mkpath(vault);
        auto app = makeApp({ u"--vault"_s, vault });
        QSignalSpy ui(app.get(), &AppController::uiActionRequested);
        app->start();
        QCOMPARE(app->status(), u"loading"_s);
        app->quickCapture();
        app->openToday();
        QCOMPARE(ui.size(), 0);
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->currentView(), u"journal"_s);
        QCOMPARE(app->currentRoute().value(u"date"_s).toString(), u"2026-10-14"_s);
        QTRY_COMPARE(ui.size(), 1);
        QCOMPARE(ui.first().first().toString(), u"capture"_s);
    }

    void quitAndTray()
    {
        auto app = makeApp({ u"--hidden"_s });
        QVERIFY(!app->startHidden()); // no tray: never start invisible
        app->setTrayAvailable(true);
        QVERIFY(app->startHidden());
        // Closing into the tray explains itself once (the hint survives restarts).
        QSignalSpy hint(app.get(), &AppController::notificationRequested);
        app->hiddenToTray();
        app->hiddenToTray();
        QCOMPARE(hint.size(), 1);
        QSignalSpy quit(app.get(), &AppController::quitRequested);
        app->quit();
        QVERIFY(app->quitting());
        QCOMPARE(quit.size(), 1);
    }

    void trayCalendar()
    {
        // The tray's calendar: the menu entry opens it, a click on the icon toggles it; Main.qml
        // places it from the anchor given here (traypopup.h; tst_shell_traypopup has the
        // geometry: without a QGuiApplication there is no screen, so the anchor comes back).
        auto app = makeApp();
        QSignalSpy ui(app.get(), &AppController::uiActionRequested);
        app->showTrayCalendar(QRect(1800, 1040, 24, 24), {});
        QCOMPARE(ui.size(), 1);
        QCOMPARE(ui.takeFirst().first().toString(), u"trayCalendar"_s);
        QCOMPARE(app->trayPopupPosition(320, 460), QRect(1800, 1040, 24, 24).center());
        app->showTrayCalendar(QRect(), QPoint(640, 1070), true);
        QCOMPARE(ui.takeFirst().first().toString(), u"toggleTrayCalendar"_s);
        QCOMPARE(app->trayPopupPosition(320, 460), QPoint(640, 1070));
        // The reopen guard (traypopup.h): nothing hidden → it opens.
        QVERIFY(app->trayPopupShouldReopen());
        // Hidden by the click itself → closed; asked once, then forgotten.
        app->trayPopupHidItselfAt(QPoint(640, 1070));
        QVERIFY(!app->trayPopupShouldReopen());
        QVERIFY(app->trayPopupShouldReopen());
        // Windows: the press on the icon hid it, Trigger comes when the button is released, a
        // moment after the 300 ms guard — still that click, it stays closed.
        const QRect icon(1800, 1040, 24, 24);
        app->trayPopupHidItselfAt(QPoint(1810, 1050));
        QTest::qWait(TrayPopupReopenGuardMs + 100);
        app->showTrayCalendar(icon, QPoint(1810, 1050), true);
        QVERIFY(!app->trayPopupShouldReopen());
        QVERIFY(app->trayPopupShouldReopen());
        // A click elsewhere hid it (the cursor away from the icon): a later click opens it.
        app->trayPopupHidItselfAt(QPoint(400, 300));
        QTest::qWait(TrayPopupReopenGuardMs + 100);
        QVERIFY(app->trayPopupShouldReopen());
        // Without a QGuiApplication the cursor is unknown: the 300 ms guard alone.
        app->trayPopupHidItself();
        QVERIFY(!app->trayPopupShouldReopen());
    }

    // ---- commands ---------------------------------------------------------------------------

    void documentationNotebook_data()
    {
        QTest::addColumn<QString>("language");
        QTest::addColumn<QString>("folder");
        QTest::newRow("en") << u"en"_s << u"/Brulion Documentation"_s;
        QTest::newRow("pl") << u"pl"_s << u"/Dokumentacja Brulionu"_s;
    }

    void documentationNotebook()
    {
        // The documentation ("Brulion Documentation", in Polish "Dokumentacja Brulionu"): opened
        // from the switcher / Ctrl+Shift+B, seeded on first use, starts on its table of contents,
        // and the toggle goes back to the user's notebook.
        QFETCH(QString, language);
        QFETCH(QString, folder);
        const QList<DemoFile> pages = docsVaultFiles(language);
        if (pages.size() < 3)
            QSKIP("this build has no documentation in this language");
        // Two pages besides the table of contents: one the user changes, one the user deletes.
        const QString contents = docsWelcomePage(language);
        QStringList others;
        for (const DemoFile &f : pages) {
            if (f.path != contents)
                others.append(f.path);
        }
        const QString changed = others.at(0);
        const QString deleted = others.at(1);
        auto app = openApp(u"moje notatki"_s, {u"--locale"_s, language});
        const QString mine = QDir::cleanPath(m_tmp.filePath(u"moje notatki"_s));
        const QString docs = app->docsVaultPath();
        QVERIFY(docs.endsWith(folder));
        QVERIFY(!app->inDocsVault());

        CommandModel *model = app->commands();
        QVERIFY(model->ids().contains(u"vault.docs"_s));
        const auto title = [&] {
            for (const QVariant &v : model->commands()) {
                if (v.toMap().value(u"id"_s).toString() == u"vault.docs")
                    return v.toMap().value(u"title"_s).toString();
            }
            return QString();
        };
        const QString toDocs = title();
        QVERIFY(!toDocs.isEmpty());

        QVERIFY(model->run(u"vault.docs"_s));
        QTRY_COMPARE(app->status(), u"ready"_s);
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(docs).absolutePath());
        QVERIFY(app->inDocsVault());
        QCOMPARE(app->currentView(), u"page"_s);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), contents);
        for (const DemoFile &f : pages)
            QVERIFY2(app->workspace()->exists(f.path), qPrintable(f.path));
        QVERIFY(title() != toDocs); // "Back to my notebook"
        QCOMPARE(app->settings()->recentVaults().size(), 1); // the documentation is not a recent notebook
        // It is the user's copy: edits and deletions are theirs.
        QVERIFY(app->workspace()->write(changed, u"- [ ] moja wersja zadań\n"_s));
        QVERIFY(!app->workspace()->deletePage(deleted).isEmpty());

        // Back: the notebook used before, on its usual home route.
        app->toggleDocsVault();
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(mine).absolutePath());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(!app->inDocsVault());
        QVERIFY(!app->workspace()->exists(contents));
        QCOMPARE(title(), toDocs);

        // The second visit brings the documentation up to date, but never over the user's edits
        // and without bringing back what the user deleted.
        app->toggleDocsVault();
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(docs).absolutePath());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(app->workspace()->exists(contents));
        QCOMPARE(app->workspace()->readFile(changed), u"- [ ] moja wersja zadań\n"_s);
        QVERIFY(!app->workspace()->exists(deleted));
    }

    void documentationNotebookFromAnOlderVersion()
    {
        // Opened in 0.3.0–0.3.2, before "Wzory matematyczne" existed (the user has kept only the
        // table of contents and changed "Zadania"): the new page arrives, the unchanged table of
        // contents is replaced by this version's, the changed page stays.
        auto app = openApp(u"aktualizacja"_s);
        app->settings()->setLanguage(u"pl"_s); // the documentation of that time was Polish
        const QString docs = app->docsVaultPath();
        QVERIFY(docs.endsWith(u"/Dokumentacja Brulionu"_s));
        QVERIFY(writeFile(QDir(docs).filePath(docsWelcomePage(u"pl")), olddocs::kTableOfContents030.toUtf8()));
        QVERIFY(writeFile(QDir(docs).filePath(u"Zadania.md"_s), "- [ ] moje zadania\n"));
        app->openDocsVault();
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(docs).absolutePath());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(app->workspace()->exists(u"Wzory matematyczne.md"_s));
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), docsWelcomePage(u"pl"));
        for (const DemoFile &f : docsVaultFiles(u"pl")) {
            if (f.path == docsWelcomePage(u"pl"))
                QCOMPARE(app->workspace()->readFile(f.path), f.content);
        }
        QCOMPARE(app->workspace()->readFile(u"Zadania.md"_s), u"- [ ] moje zadania\n"_s);
        QVERIFY(!app->workspace()->exists(u"Obliczenia.md"_s)); // deleted back then: stays deleted
    }

    void switchingNotebooksDoesNotCarrySyncOver()
    {
        // Syncing belongs to one notebook: switching to the documentation (or another notebook)
        // must not point the same server folder at it — notes would flow between notebooks.
        auto app = openApp(u"synced"_s);
        const QString mine = QDir::cleanPath(m_tmp.filePath(u"synced"_s));
        AppSettings *settings = app->settings();
        settings->setNextcloudUrl(u"https://chmura.example.pl"_s);
        settings->setNextcloudUser(u"Łucja"_s);
        QVERIFY(settings->setNextcloudPassword(u"hasło-aplikacji"_s));
        settings->setNextcloudFolder(u"Notatki"_s);
        settings->setNextcloudEnabled(true);
        QVERIFY(app->workspace()->sync()->active());

        app->openDocsVault();
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(app->docsVaultPath()).absolutePath());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(!settings->nextcloudEnabled());
        QVERIFY(!app->workspace()->sync()->active());

        app->toggleDocsVault();
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(mine).absolutePath());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(settings->nextcloudEnabled());
        QCOMPARE(settings->nextcloudFolder(), u"Notatki"_s);
        QVERIFY(app->workspace()->sync()->active());

        // Another notebook of the user starts without sync as well.
        app->openVault(m_tmp.filePath(u"other"_s));
        QTRY_COMPARE(app->workspace()->rootPath(), QDir(m_tmp.filePath(u"other"_s)).absolutePath());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(!settings->nextcloudEnabled());
        QVERIFY(!app->workspace()->sync()->active());
    }

    void documentationNotebookWithoutOtherNotebook()
    {
        // Started in the documentation with no other notebook known: "back" shows the start screen.
        auto app = makeApp();
        app->start();
        app->openDocsVault();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(app->inDocsVault());
        // Quick capture has nowhere to go but the documentation: it says so and writes nothing.
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        QSignalSpy ui(app.get(), &AppController::uiActionRequested);
        app->quickCapture();
        QCOMPARE(toasts.size(), 1);
        QCOMPARE(ui.size(), 0);
        QVERIFY(app->inDocsVault());
        QCOMPARE(app->status(), u"ready"_s);
        app->toggleDocsVault();
        QCOMPARE(app->status(), u"onboarding"_s);
        QVERIFY(!app->inDocsVault());
    }

    void documentationKeepsTheArmedReminders()
    {
        // Reading the documentation must not disarm the user's alarms: it has no reminders of its
        // own, and its empty set would replace the armed one (on Android every alarm is cancelled).
        FakeSink sink;
        auto app = makeApp();
        Workspace *ws = app->workspace();
        ws->sync()->setSyncthingDiscovery(false);
        ws->reminders()->setSink(&sink);
        const QString mine = QDir(m_tmp.filePath(u"budzik"_s)).absolutePath();
        QVERIFY(writeFile(mine + u"/Plan.md"_s, "- Pobudka na pociąg ⏰! 2026-10-15 05:45\n"));
        app->start();
        app->openVault(mine);
        QTRY_COMPARE(app->status(), u"ready"_s);
        QTRY_VERIFY(ws->reminders()->isRunning());
        QCOMPARE(sink.armed(), QStringList{u"Pobudka na pociąg"_s});

        const qsizetype calls = sink.scheduled.size();
        app->toggleDocsVault(); // Ctrl+Shift+B
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QTRY_VERIFY(ws->ready());
        QVERIFY(!ws->reminders()->isRunning());
        QCOMPARE(sink.scheduled.size(), calls); // the armed set stays as it was

        app->toggleDocsVault();
        QTRY_COMPARE(ws->rootPath(), mine);
        QTRY_VERIFY(ws->reminders()->isRunning());
        QCOMPARE(sink.armed(), QStringList{u"Pobudka na pociąg"_s});

        // Another notebook of the user arms its own reminders instead (the guide says so).
        const QString other = QDir(m_tmp.filePath(u"budzik-inny"_s)).absolutePath();
        app->openVault(other);
        QTRY_COMPARE(ws->rootPath(), other);
        QTRY_VERIFY(ws->reminders()->isRunning());
        QVERIFY(sink.armed().isEmpty());
    }

    void restartLeavesTheDocumentation()
    {
        // Quit while reading the documentation: the next start opens the user's notebook, so quick
        // capture (the launcher, Ctrl+Shift+N) and the journal write there.
        auto app = openApp(u"po restarcie"_s);
        const QString mine = QDir(m_tmp.filePath(u"po restarcie"_s)).absolutePath();
        const QString docs = app->docsVaultPath();
        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        for (const QVariant &v : app->settings()->recentVaults())
            QVERIFY(v.toMap().value(u"path"_s).toString() != docs);
        AppController::Options o;
        o.settingsFile = app->settings()->fileName();
        o.dataDir = app->dataDir();
        app.reset();

        AppController again(o);
        again.setClock([] { return QDateTime(QDate(2026, 10, 14), QTime(10, 0)); });
        again.start();
        QTRY_COMPARE(again.status(), u"ready"_s);
        QVERIFY(!again.inDocsVault());
        QCOMPARE(again.workspace()->rootPath(), mine);
        QVERIFY(again.capture(u"Zadzwonić do mamy jutro o 18"_s));
        QVERIFY(QFile::exists(mine + u"/journals/2026-10-14.md"_s));
        QVERIFY(!QFile::exists(docs + u"/journals/2026-10-14.md"_s));
    }

    void startAfterOlderVersionLeftInTheDocumentation()
    {
        // 0.3.0–0.3.5 stored the documentation as the current and most recent notebook.
        auto app = makeApp();
        const QString mine = QDir(m_tmp.filePath(u"żółw"_s)).absolutePath();
        QVERIFY(QDir().mkpath(mine));
        app->settings()->addRecentVault(mine);
        app->settings()->addRecentVault(app->docsVaultPath());
        app->start();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->workspace()->rootPath(), mine);
        QVERIFY(!app->inDocsVault());

        // Only the documentation known: the start screen, with nothing set to reopen it.
        auto alone = makeApp();
        alone->settings()->addRecentVault(alone->docsVaultPath());
        alone->start();
        QCOMPARE(alone->status(), u"onboarding"_s);
        QVERIFY(alone->settings()->currentVault().isEmpty());
    }

    void startForgetsTheDocumentationAmongRecents()
    {
        // 0.3.0–0.3.5 listed the documentation among the recent notebooks; the start screen and
        // the switcher offered it until it was opened again. Starting drops it, whichever notebook
        // opens, and opening the documentation never lists it again.
        const auto listed = [](AppController &a, const QString &path) {
            for (const QVariant &v : a.settings()->recentVaults()) {
                if (v.toMap().value(u"path"_s).toString() == path)
                    return true;
            }
            return false;
        };
        auto app = makeApp();
        const QString mine = QDir(m_tmp.filePath(u"zeszyt żółwia"_s)).absolutePath();
        const QString other = QDir(m_tmp.filePath(u"inny zeszyt"_s)).absolutePath();
        QVERIFY(QDir().mkpath(mine));
        QVERIFY(QDir().mkpath(other));
        app->settings()->addRecentVault(other);
        app->settings()->addRecentVault(app->docsVaultPath());
        app->settings()->addRecentVault(mine);
        QVERIFY(listed(*app, app->docsVaultPath()));
        app->start();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->workspace()->rootPath(), mine);
        QVERIFY(!listed(*app, app->docsVaultPath()));
        QVERIFY(listed(*app, mine));
        QVERIFY(listed(*app, other));

        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(!listed(*app, app->docsVaultPath()));
        // Its folder opened by another spelling is the documentation too.
        app->toggleDocsVault();
        QTRY_COMPARE(app->workspace()->rootPath(), mine);
        app->openVault(app->docsVaultPath() + u"/"_s);
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(!listed(*app, app->docsVaultPath()));
        QVERIFY(listed(*app, mine));

        // Only the documentation listed: the start screen, with an empty list.
        auto alone = makeApp();
        alone->settings()->addRecentVault(alone->docsVaultPath());
        alone->start();
        QCOMPARE(alone->status(), u"onboarding"_s);
        QVERIFY(alone->settings()->recentVaults().isEmpty());
    }

    void quickCaptureLeavesTheDocumentation()
    {
        // Ctrl+Shift+N, the "+" button or the launcher while reading the documentation: back to
        // the user's notebook, and the dialog opens there. Nothing is written into the docs.
        auto app = openApp(u"szybka notatka"_s);
        const QString mine = QDir(m_tmp.filePath(u"szybka notatka"_s)).absolutePath();
        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(!app->capture(u"Kupić mleko"_s));
        QVERIFY(!QFile::exists(app->docsVaultPath() + u"/journals/2026-10-14.md"_s));

        QSignalSpy ui(app.get(), &AppController::uiActionRequested);
        app->quickCapture();
        QTRY_COMPARE(app->workspace()->rootPath(), mine);
        QTRY_COMPARE(ui.size(), 1);
        QCOMPARE(ui.first().first().toString(), u"capture"_s);
        QVERIFY(!app->inDocsVault());
        QVERIFY(app->capture(u"Kupić mleko"_s));
        QVERIFY(QFile::exists(mine + u"/journals/2026-10-14.md"_s));
    }

    void backToAMissingNotebookCreatesNothing()
    {
        // The user's folder is deleted (moved, on an unplugged card) while the documentation is
        // open: "back" must not create an empty notebook there, as start() never does.
        auto app = openApp(u"USB/Notatki"_s);
        const QString mine = QDir(m_tmp.filePath(u"USB/Notatki"_s)).absolutePath();
        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(QDir(m_tmp.filePath(u"USB"_s)).removeRecursively());
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        app->toggleDocsVault(); // Ctrl+Shift+B
        QCOMPARE(app->status(), u"ready"_s);
        QTest::qWait(50);
        QCOMPARE(app->status(), u"ready"_s);
        QVERIFY(app->inDocsVault());
        QVERIFY(!QDir(mine).exists());
        QCOMPARE(toasts.size(), 1);
        QVERIFY(toasts.first().first().toString().contains(QDir::toNativeSeparators(mine)));
        QVERIFY(app->lastUserVault().isEmpty()); // dropped from the list

        // The same for the switcher in the sidebar and the start screen's list.
        auto other = makeApp();
        const QString gone = QDir(m_tmp.filePath(u"usunięty notatnik"_s)).absolutePath();
        const QString kept = QDir(m_tmp.filePath(u"istniejący notatnik"_s)).absolutePath();
        QVERIFY(QDir().mkpath(kept));
        other->settings()->addRecentVault(kept);
        other->settings()->addRecentVault(gone);
        QVERIFY(!other->openRecentVault(gone));
        QVERIFY(!QFileInfo::exists(gone));
        QCOMPARE(other->settings()->recentVaults().size(), 1);
        QCOMPARE(other->status(), u"boot"_s);
        QVERIFY(other->openRecentVault(kept));
        QTRY_COMPARE(other->status(), u"ready"_s);
        QCOMPARE(other->workspace()->rootPath(), kept);
    }

    void missingRecentNotebookStaysMarked()
    {
        // A notebook on a drive that is not plugged in (no temporary folder): opening it says so
        // and creates nothing; it stays on the list, marked, until it is removed from it.
        auto app = makeApp();
        const QString usb = u"/brulion-test-missing-%1/PENDRIVE/Zeszyt na wyjazd"_s.arg(QCoreApplication::applicationPid());
        const QString kept = QDir(m_tmp.filePath(u"zeszyt domowy"_s)).absolutePath();
        QVERIFY(QDir().mkpath(kept));
        app->settings()->addRecentVault(kept);
        app->settings()->addRecentVault(usb);
        RecentNotebooks *recent = app->recentNotebooks();
        QCOMPARE(recent->count(), 2);
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        QVERIFY(!app->openRecentVault(usb));
        QCOMPARE(toasts.size(), 1);
        QVERIFY(toasts.first().first().toString().contains(QDir::toNativeSeparators(usb)));
        QVERIFY(!QFileInfo::exists(usb));
        QCOMPARE(app->settings()->recentVaults().size(), 2);
        QCOMPARE(recent->availability(usb), u"missing"_s);
        QCOMPARE(recent->unavailableCount(), 1);
        // The start keeps it too (it is no temporary folder), and shows the start screen.
        app->start();
        QCOMPARE(app->status(), u"onboarding"_s);
        QCOMPARE(recent->count(), 2);
        recent->remove(usb);
        QCOMPARE(app->settings()->recentVaults().size(), 1);
        QCOMPARE(recent->indexOf(kept), 0);
    }

    void startDropsVanishedTemporaryNotebooks()
    {
        // A test run's notebook in the temporary folder, long gone: the start drops it from the
        // list (not marked); another one that exists stays.
        auto app = makeApp();
        const QString gone = QDir(m_tmp.filePath(u"scratchpad/vault"_s)).absolutePath();
        const QString kept = QDir(m_tmp.filePath(u"notatki"_s)).absolutePath();
        QVERIFY(QDir().mkpath(kept));
        app->settings()->addRecentVault(gone);
        app->settings()->addRecentVault(kept);
        QVERIFY(app->recentNotebooks()->isTemporary(gone));
        QCOMPARE(app->recentNotebooks()->count(), 2);
        app->start();
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->workspace()->rootPath(), kept);
        QCOMPARE(app->settings()->recentVaults().size(), 1);
        QCOMPARE(app->recentNotebooks()->indexOf(gone), -1);
        QVERIFY(!QFileInfo::exists(gone));
    }

    void reminderTapLeavesTheDocumentation()
    {
        // Android rings the user's alarms while the documentation is open: tapping one opens its
        // note in the user's notebook instead of "the note no longer exists".
        auto app = openApp(u"dotknięcie"_s);
        const QString mine = QDir(m_tmp.filePath(u"dotknięcie"_s)).absolutePath();
        QVERIFY(app->workspace()->write(u"Plan.md"_s, u"- Pobudka ⏰! 2026-10-15 05:45\n"_s));
        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        app->openNotification(u"Plan.md"_s, 0);
        QTRY_COMPARE(app->workspace()->rootPath(), mine);
        QTRY_COMPARE(app->currentRoute().value(u"path"_s).toString(), u"Plan.md"_s);
        QCOMPARE(app->currentView(), u"page"_s);
        QCOMPARE(toasts.size(), 0);
    }

    void reminderTapOnAPageTheDocumentationAlsoHas()
    {
        // The user's own "Tasks.md" (the English documentation has a page of that name too): a tap
        // while reading the documentation opens the user's page, never the documentation's.
        auto app = openApp(u"moje zadania"_s);
        const QString mine = QDir(m_tmp.filePath(u"moje zadania"_s)).absolutePath();
        const QString text = u"- [ ] Oddać książkę do biblioteki ⏰ 2026-10-15 09:00\n"_s;
        QVERIFY(app->workspace()->write(u"Tasks.md"_s, text));
        app->toggleDocsVault();
        QTRY_VERIFY(app->inDocsVault());
        QTRY_COMPARE(app->status(), u"ready"_s);
        QVERIFY(app->workspace()->exists(u"Tasks.md"_s)); // the documentation's page
        app->openNotification(u"Tasks.md"_s, 0);
        QTRY_COMPARE(app->workspace()->rootPath(), mine);
        QTRY_COMPARE(app->currentRoute().value(u"path"_s).toString(), u"Tasks.md"_s);
        QVERIFY(!app->inDocsVault());
        QCOMPARE(app->workspace()->readFile(u"Tasks.md"_s), text);

        // No notebook of the user to go back to: the documentation's page never opens instead.
        auto alone = makeApp();
        alone->start();
        alone->openDocsVault();
        QTRY_VERIFY(alone->inDocsVault());
        QTRY_COMPARE(alone->status(), u"ready"_s);
        QSignalSpy toasts(alone.get(), &AppController::toastRequested);
        const QVariantMap before = alone->currentRoute();
        alone->openNotification(u"Tasks.md"_s, 3);
        QCOMPARE(alone->currentRoute(), before);
        QCOMPARE(toasts.size(), 1);
        QVERIFY(alone->inDocsVault());
    }

    // The editor's toasts with a button ("Undo" after deleting blocks): AppController keeps the
    // function and has the shell's toast host (Main.qml) show the toast by id; the host's button
    // runs it once. toastWithAction() (compiled QML) reports the button by id, toastRestore()
    // brings pages back from the trash.
    void toastWithAction()
    {
        auto app = openApp(u"toastaction"_s);
        QJSEngine engine;
        const QJSValue undo = engine.evaluate(u"var undone = 0; (function () { undone += 1 })"_s);
        QVERIFY(undo.isCallable());
        QSignalSpy plain(app.get(), &AppController::toastRequested);
        QSignalSpy shown(app.get(), &AppController::toastWithActionRequested);
        QSignalSpy triggered(app.get(), &AppController::toastActionTriggered);
        QSignalSpy removed(app.get(), &AppController::toastRemoved);
        app->toastAction(u"Usunięto 3 bloki"_s, u"info"_s, u"Cofnij"_s, undo);
        QCOMPARE(shown.size(), 1);
        QCOMPARE(plain.size(), 0);
        const QList<QVariant> args = shown.first();
        const int functionId = args.at(0).toInt();
        QVERIFY(functionId > 0);
        QCOMPARE(args.at(1).toString(), u"Usunięto 3 bloki"_s);
        QCOMPARE(args.at(2).toString(), u"info"_s);
        QCOMPARE(args.at(3).toString(), u"Cofnij"_s);
        app->setToastHostId(functionId, 7);
        app->hostToastActionTriggered(8); // another toast of the host: nothing
        QCOMPARE(engine.globalObject().property(u"undone"_s).toInt(), 0);
        app->hostToastActionTriggered(7);
        QCOMPARE(engine.globalObject().property(u"undone"_s).toInt(), 1);
        app->hostToastActionTriggered(7); // once
        app->hostToastRemoved(7);
        QCOMPARE(engine.globalObject().property(u"undone"_s).toInt(), 1);
        QCOMPARE(triggered.size(), 0);
        QCOMPARE(removed.size(), 0); // its button was pressed: not "gone without"

        // Without a function: the button is reported by the id toastWithAction() gave.
        const int id = app->toastWithAction(u"Przeniesiono „Zażółć”"_s, u"success"_s, u"Cofnij"_s);
        QVERIFY(id > functionId);
        QCOMPARE(shown.size(), 2);
        QCOMPARE(shown.at(1).at(0).toInt(), id);
        QCOMPARE(shown.at(1).at(2).toString(), u"success"_s);
        app->setToastHostId(id, 9);
        app->hostToastActionTriggered(9);
        QCOMPARE(triggered.size(), 1);
        QCOMPARE(triggered.first().at(0).toInt(), id);

        // A toast that went without its button pressed forgets its action.
        const int gone = app->toastWithAction(u"Ślad"_s, u"info"_s, u"Cofnij"_s);
        app->setToastHostId(gone, 10);
        app->hostToastRemoved(10);
        QCOMPARE(removed.size(), 1);
        QCOMPARE(removed.first().at(0).toInt(), gone);
        app->hostToastActionTriggered(10);
        QCOMPARE(triggered.size(), 1);
        app->hostToastRemoved(10); // once
        app->hostToastRemoved(99); // a toast of the host that had no button
        QCOMPARE(removed.size(), 1);

        // toastRestore(): the pages come back from the trash, also with no view left.
        const QString page = app->workspace()->createPage(u"Gęś"_s);
        QVERIFY(!page.isEmpty());
        const QString trashed = app->workspace()->deletePage(page);
        QVERIFY(!trashed.isEmpty());
        QVERIFY(!app->workspace()->exists(page));
        const int restore = app->toastRestore(u"Przeniesiono do kosza"_s, u"Cofnij"_s, {trashed});
        QCOMPARE(shown.size(), 4);
        QCOMPARE(shown.last().at(0).toInt(), restore);
        QCOMPARE(shown.last().at(2).toString(), u"info"_s);
        app->setToastHostId(restore, 11);
        app->hostToastActionTriggered(11);
        QVERIFY(app->workspace()->exists(page));
        QCOMPARE(triggered.size(), 1);
    }

    // Code mode's commands (docs/CODE.md "Shortcuts"): their shortcuts in ShortcutMap's scope "code"
    // (Ctrl+O beside "Go to page…"), the shown project's scripts as "Run: …" with their own
    // shortcuts, what they do (navigations, uiActions "code:<what>"), and a deleted thread's Undo
    // through the toast (the page back from the trash).
    void codeModeCommands()
    {
        auto app = openApp(u"kodowy"_s);
        const QString folder = m_tmp.filePath(u"Kalkulator żółwia"_s);
        QVERIFY(QDir().mkpath(folder));
        {
            QFile t3(folder + u"/t3.json"_s);
            QVERIFY(t3.open(QIODevice::WriteOnly));
            t3.write(R"({"scripts":[{"name":"Budowanie","command":"make","icon":"build"}]})");
        }
        CodeProjects *projects = app->workspace()->projects();
        const QString id = projects->add(folder);
        QVERIFY(!id.isEmpty());
        projects->setScripts(id, {QVariantMap{{u"name"_s, u"Testy"_s}, {u"command"_s, u"ctest"_s},
                                              {u"icon"_s, u"test"_s}, {u"shortcut"_s, u"Ctrl+Alt+T"_s}}});
        app->settings()->setAppMode(u"code"_s);
        app->navigate({{u"view"_s, u"code"_s}, {u"new"_s, true}, {u"project"_s, id}});
        CommandModel *model = app->commands();
        ShortcutMap *keys = app->shortcuts();
        QVERIFY(model->ids().contains(u"code.newLocalThread"_s));
        QCOMPARE(keys->sequence(u"code.openInEditor"_s), u"Ctrl+O"_s);
        QCOMPARE(keys->sequence(u"page.switch"_s), u"Ctrl+O"_s);
        QCOMPARE(keys->scopeOf(u"code.openInEditor"_s), u"code"_s);
        QCOMPARE(keys->sequence(u"code.toggleChanges"_s), u"Ctrl+D"_s);
        QCOMPARE(keys->sequence(u"code.newThread"_s), u"Ctrl+Shift+O"_s);
        QCOMPARE(keys->sequence(u"code.renameThread"_s), u"F2"_s);
        QCOMPARE(keys->sequence(u"page.rename"_s), u"F2"_s);
        QVERIFY(keys->title(u"code.branches"_s).startsWith(u"Code mode: "_s));
        // The shown project's scripts, the device's and its t3.json's.
        const QString testy = u"code.script.%1.testy"_s.arg(id);
        const QString build = u"code.script.%1.budowanie"_s.arg(id);
        QVERIFY(model->ids().contains(testy) && model->ids().contains(build));
        QCOMPARE(keys->sequence(testy), u"Ctrl+Alt+T"_s);
        bool titled = false;
        for (const QVariant &v : model->commands()) {
            const QVariantMap c = v.toMap();
            if (c.value(u"id"_s) == testy)
                titled = c.value(u"title"_s).toString() == u"Run: Testy — Kalkulator żółwia"_s
                         && c.value(u"shortcut"_s) == u"Ctrl+Alt+T"_s && c.value(u"icon"_s) == u"circle-check"_s;
        }
        QVERIFY(titled);
        // What they do.
        QSignalSpy actions(app.get(), &AppController::uiActionRequested);
        QVERIFY(model->run(u"code.branches"_s));
        QVERIFY(model->run(testy));
        QVERIFY(model->run(u"code.toggleChanges"_s));
        QVERIFY(!model->run(u"code.renameThread"_s)); // (a new thread: nothing to rename)
        QCOMPARE(strings(actions), (QStringList{u"code:branches"_s, u"code:script:testy"_s, u"code:toggleChanges"_s}));
        QVERIFY(model->run(u"code.newLocalThread"_s));
        QCOMPARE(app->currentRoute().value(u"env"_s).toString(), u"local"_s);
        QCOMPARE(app->currentRoute().value(u"project"_s).toString(), id);
        // Elsewhere (Notes mode's views): no script of the project, the commands off.
        app->settings()->setAppMode(u"notes"_s);
        app->navigate({{u"view"_s, u"tasks"_s}});
        QVERIFY(!model->ids().contains(testy));
        QVERIFY(!model->run(u"code.branches"_s));
        // A deleted thread's Undo (CodeProjects.keepUndo): its page back from the trash.
        const QString page = app->workspace()->createPage(u"Wątek do kosza"_s);
        const QString trashed = app->workspace()->deletePage(page);
        QVERIFY(!trashed.isEmpty() && !app->workspace()->exists(page));
        const int toast = app->toastWithAction(u"Wątek trafił do kosza"_s, u"info"_s, u"Cofnij"_s);
        projects->keepUndo(toast, {trashed}, id, QString(), QString(), false);
        app->setToastHostId(toast, 31);
        app->hostToastActionTriggered(31);
        QVERIFY(app->workspace()->exists(page));
    }

    // The breadcrumb's folders (the top bar): every folder down to the one given.
    void folderChain_data()
    {
        QTest::addColumn<QString>("folder");
        QTest::addColumn<QStringList>("chain");
        QTest::newRow("none") << QString() << QStringList();
        QTest::newRow("one") << u"Projekty"_s << QStringList{u"Projekty"_s};
        QTest::newRow("three") << u"Firma/Łódź/Zażółć"_s
                               << QStringList{u"Firma"_s, u"Firma/Łódź"_s, u"Firma/Łódź/Zażółć"_s};
        // As JavaScript's split("/") did: empty parts stay.
        QTest::newRow("empty part") << u"a//b"_s << QStringList{u"a"_s, u"a/"_s, u"a//b"_s};
        QTest::newRow("trailing slash") << u"a/"_s << QStringList{u"a"_s, u"a/"_s};
    }
    void folderChain()
    {
        QFETCH(QString, folder);
        QFETCH(QStringList, chain);
        auto app = makeApp();
        QCOMPARE(app->folderChain(folder), chain);
    }

    // OpenIn.begin / end (compiled QML): one navigation between them goes to a new tab.
    void beginEndOpenIn()
    {
        auto app = openApp(u"openinpair"_s);
        const QString a = app->workspace()->createPage(u"Zażółć"_s);
        const QString b = app->workspace()->createPage(u"Gęś"_s);
        const int tabs = app->tabCount();
        app->beginOpenIn(u"tab"_s);
        app->openPage(a, -1, false);
        app->endOpenIn();
        QCOMPARE(app->tabCount(), tabs + 1);
        QCOMPARE(app->currentRoute(), page(a));
        // Nothing navigated between them: nothing left pending.
        app->beginOpenIn(u"tab"_s);
        app->endOpenIn();
        app->openPage(b, -1, false);
        QCOMPARE(app->tabCount(), tabs + 1);
        QCOMPARE(app->currentRoute(), page(b));
    }

    // ---- tabs (tabs.h; docs/UI.md "Tabs, split view and windows") ------------------------------

    // Every tab has its own history; currentRoute and back/forward are the focused tab's.
    void tabsHaveTheirOwnHistory()
    {
        auto app = openApp(u"karty"_s);
        Workspace *ws = app->workspace();
        const QString a = ws->createPage(u"Źródła"_s);
        const QString b = ws->createPage(u"Łąki"_s);
        const int first = app->focusedTab();
        QCOMPARE(app->tabCount(), 1);
        app->openPage(a);
        QSignalSpy tabsSpy(app.get(), &AppController::tabsChanged);
        QSignalSpy routes(app.get(), &AppController::tabRouteChanged);
        QSignalSpy current(app.get(), &AppController::currentRouteChanged);
        const int second = app->newTab();
        QVERIFY(second > 0 && second != first);
        QCOMPARE(app->tabCount(), 2);
        QCOMPARE(app->focusedTab(), second);
        QCOMPARE(app->activeTab(), second);
        QVERIFY(app->atHome()); // a new tab shows the home route, with nothing to go back to
        QVERIFY(!app->canGoBack());
        QCOMPARE(tabsSpy.size(), 1);
        QCOMPARE(routes.size(), 1);
        QCOMPARE(routes.first().first().toInt(), second);
        QCOMPARE(current.size(), 1);
        app->openPage(b);
        QCOMPARE(app->tabRoute(first), page(a));
        QCOMPARE(app->tabRoute(second), page(b));
        QVERIFY(app->previousTab());
        QCOMPARE(app->currentRoute(), page(a));
        QVERIFY(app->canGoBack());
        QVERIFY(app->nextTab());
        QCOMPARE(app->currentRoute(), page(b));
        QVERIFY(app->back());
        QVERIFY(app->atHome());
        QCOMPARE(app->tabRoute(first), page(a)); // untouched
        QVERIFY(app->tabCanGoForward(second));
        QVERIFY(!app->tabCanGoForward(first));
        QVERIFY(!app->tabCanGoBack(4242));
        QVERIFY(app->tabRoute(4242).isEmpty());
        // The bar's data for QML.
        const QVariantList bar = app->tabs();
        QCOMPARE(bar.size(), 2);
        QCOMPARE(bar.at(0).toMap().value(u"id"_s).toInt(), first);
        QCOMPARE(bar.at(0).toMap().value(u"route"_s).toMap(), page(a));
        QVERIFY(bar.at(0).toMap().value(u"canGoBack"_s).toBool());
        // Ctrl+1 / Ctrl+9, moving, closing.
        QVERIFY(app->selectTabAt(0));
        QCOMPARE(app->focusedTab(), first);
        QVERIFY(app->selectTabAt(-1));
        QCOMPARE(app->focusedTab(), second);
        QVERIFY(!app->selectTabAt(-1)); // already there
        QCOMPARE(app->tabIndex(first), 0);
        QCOMPARE(app->tabIndex(second), 1);
        QCOMPARE(app->tabIndex(4242), -1);
        QVERIFY(app->moveTab(1, 0));
        QCOMPARE(app->tabs().first().toMap().value(u"id"_s).toInt(), second);
        QCOMPARE(app->tabIndex(second), 0); // the bar's tab stands where it was moved
        QCOMPARE(app->tabIndex(first), 1);
        QVERIFY(app->closeTab(second));
        QCOMPARE(app->tabCount(), 1);
        QCOMPARE(app->currentRoute(), page(a));
        QVERIFY(!app->nextTab()); // one tab
        QVERIFY(app->closeTab());
        QCOMPARE(app->tabCount(), 1);
        QVERIFY(app->atHome()); // the last tab closed: a fresh one at home
    }

    // openIn(): a click's navigation in a new tab or window; nothing else is affected.
    void openInNewTabOrWindow()
    {
        auto app = openApp(u"otworz"_s);
        const QString a = app->workspace()->createPage(u"Gęś"_s);
        QJSEngine engine;
        QJSEngine::setObjectOwnership(app.get(), QJSEngine::CppOwnership);
        engine.globalObject().setProperty(u"app"_s, engine.newQObject(app.get()));
        const QJSValue open = engine.evaluate(u"(function () { app.openPage(\"Gęś.md\", -1, false) })"_s);
        const QJSValue nothing = engine.evaluate(u"(function () { })"_s);
        QVERIFY(open.isCallable());
        app->openIn(u"tab"_s, open);
        QCOMPARE(app->tabCount(), 2);
        QCOMPARE(app->currentRoute(), page(a));
        QVERIFY(!app->canGoBack());
        QCOMPARE(app->tabRoute(app->tabs().first().toMap().value(u"id"_s).toInt()).value(u"view"_s).toString(),
                 u"journals"_s);
        // A function that navigates nowhere leaves nothing pending for the next navigation.
        app->openIn(u"tab"_s, nothing);
        app->openIn(u"tab"_s, QJSValue(42)); // not a function: nothing
        app->navigate(view(u"tasks"_s));
        QCOMPARE(app->tabCount(), 2);
        QCOMPARE(app->currentView(), u"tasks"_s);
        // Another target: as usual.
        app->openIn(u"somewhere"_s, open);
        QCOMPARE(app->tabCount(), 2);
        QCOMPARE(app->currentRoute(), page(a));
        // A window of its own (desktop builds: these tests); its navigation is its own while it is
        // active, the main window's routes stay.
        QVERIFY(app->windowsAllowed());
        QSignalSpy windows(app.get(), &AppController::windowTabsChanged);
        app->openIn(u"window"_s, open);
        QCOMPARE(windows.size(), 1);
        QCOMPARE(app->windowTabs().size(), 1);
        const int w = app->windowTabs().first().toInt();
        QCOMPARE(app->activeTab(), w);
        QCOMPARE(app->tabCount(), 2); // not in the bar
        app->navigate(view(u"calendar"_s));
        QCOMPARE(app->tabRoute(w).value(u"view"_s).toString(), u"calendar"_s);
        QCOMPARE(app->currentRoute(), page(a)); // the main window's tab
        QVERIFY(app->back(w));
        QCOMPARE(app->tabRoute(w), page(a));
        app->mainWindowActivated();
        QCOMPARE(app->activeTab(), app->focusedTab());
        app->navigate(view(u"graph"_s));
        QCOMPARE(app->currentView(), u"graph"_s);
        QCOMPARE(app->tabRoute(w), page(a));
        // Back into the bar, and out again.
        QVERIFY(app->attachTab(w));
        QCOMPARE(app->tabCount(), 3);
        QVERIFY(app->windowTabs().isEmpty());
        QCOMPARE(app->focusedTab(), w);
        QVERIFY(app->detachTab(w));
        QCOMPARE(app->windowTabs().size(), 1);
        QVERIFY(app->closeTab(w)); // the window closed
        QVERIFY(app->windowTabs().isEmpty());
        QCOMPARE(app->tabCount(), 2);
    }

    // The split view: a second pane beside the main one (wide windows only).
    void splitView()
    {
        auto app = openApp(u"podzial"_s);
        const QString a = app->workspace()->createPage(u"Lewa strona"_s);
        app->openPage(a);
        app->setSidePanelAllowed(false);
        QVERIFY(!app->splitView()); // a phone shows one view
        app->setSidePanelAllowed(true);
        QVERIFY(app->splitView());
        QVERIFY(app->splitTab() != 0);
        QVERIFY(app->splitFocused());
        QCOMPARE(app->focusedTab(), app->splitTab());
        QCOMPARE(app->currentRoute(), page(a)); // a copy of the focused tab
        app->navigate(view(u"tasks"_s));
        QCOMPARE(app->tabRoute(app->mainTab()), page(a));
        QVERIFY(app->focusPane(false));
        QCOMPARE(app->currentRoute(), page(a));
        QVERIFY(app->focusPane(true));
        QCOMPARE(app->currentView(), u"tasks"_s);
        QVERIFY(app->closeSplit());
        QCOMPARE(app->splitTab(), 0);
        QCOMPARE(app->tabCount(), 2); // its tab stays in the bar
        QCOMPARE(app->currentRoute(), page(a));
        // The commands.
        CommandModel *model = app->commands();
        QVERIFY(model->run(u"view.split"_s));
        QVERIFY(app->splitTab() != 0);
        QVERIFY(!model->run(u"view.split"_s)); // already split
        QVERIFY(model->run(u"view.closeSplit"_s));
        QCOMPARE(app->splitTab(), 0);
        QVERIFY(model->run(u"tab.new"_s));
        QCOMPARE(app->tabCount(), 4);
        QVERIFY(model->run(u"tab.previous"_s));
        QVERIFY(model->run(u"tab.next"_s));
        QVERIFY(model->run(u"tab.close"_s));
        QCOMPARE(app->tabCount(), 3);
        QVERIFY(model->run(u"tab.duplicate"_s));
        QCOMPARE(app->tabCount(), 4);
        QVERIFY(model->run(u"window.open"_s));
        QCOMPARE(app->windowTabs().size(), 1);
    }

    // Renamed pages are followed in every tab; deleted ones leave every tab's history.
    void tabsFollowRenamesAndDeletions()
    {
        auto app = openApp(u"kartyzmiany"_s);
        Workspace *ws = app->workspace();
        const QString a = ws->createPage(u"Żaba"_s);
        const QString b = ws->createPage(u"Inna"_s);
        app->openPage(a);
        const int second = app->openTab(page(a));
        app->openPage(b);
        const int window = app->openWindow(page(a));
        QSignalSpy routes(app.get(), &AppController::tabRouteChanged);
        const QString renamed = ws->renamePage(a, u"Ropucha"_s);
        QCOMPARE(app->tabRoute(app->tabs().first().toMap().value(u"id"_s).toInt()), page(renamed));
        QCOMPARE(app->tabRoute(window), page(renamed));
        QCOMPARE(routes.size(), 2); // the first tab and the window; the second tab shows another page
        QVERIFY(!ws->deletePage(renamed).isEmpty());
        QCOMPARE(app->tabRoute(window).value(u"view"_s).toString(), u"journals"_s);
        QCOMPARE(app->tabRoute(app->tabs().first().toMap().value(u"id"_s).toInt()).value(u"view"_s).toString(),
                 u"journals"_s);
        // The second tab shows another page: only its back list lost the page.
        QCOMPARE(app->tabRoute(second), page(b));
        QVERIFY(!app->tabCanGoBack(second));
    }

    // The tabs are a device setting per notebook: they come back when it opens again, also after
    // a restart; pages gone meanwhile drop out; another notebook has its own.
    void tabsAreKeptPerNotebook()
    {
        auto app = openApp(u"Notatnik z kartami"_s);
        Workspace *ws = app->workspace();
        const QString a = ws->createPage(u"Pierwsza"_s);
        const QString b = ws->createPage(u"Druga"_s);
        const QString gone = ws->createPage(u"Zniknie"_s);
        app->openPage(a);
        app->openTab(page(b));
        app->openTab(page(gone));
        app->setTabViewState(app->focusedTab(), {{u"row"_s, 5}});
        app->selectTabAt(1);
        app->setTabViewState(app->focusedTab(), {{u"row"_s, 9}, {u"offset"_s, 14}});
        const QString first = ws->rootPath();
        // Another notebook: one tab at home.
        app->openVault(m_tmp.filePath(u"Drugi notatnik"_s));
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->tabCount(), 1);
        QVERIFY(app->atHome());
        app->openTab(view(u"tasks"_s));
        // Back to the first: its three tabs, the second one shown, with its view state.
        app->openVault(first);
        QTRY_COMPARE(app->status(), u"ready"_s);
        QCOMPARE(app->tabCount(), 3);
        QCOMPARE(app->currentRoute(), page(b));
        QCOMPARE(app->tabViewState(app->focusedTab()).value(u"row"_s).toInt(), 9);
        QVERIFY(app->tabCanGoBack(app->tabs().first().toMap().value(u"id"_s).toInt()));
        // The page deleted while the notebook was closed (another program, sync) is gone.
        AppController::Options o;
        o.settingsFile = app->settings()->fileName();
        o.dataDir = app->dataDir();
        app->saveTabs();
        app.reset();
        QVERIFY(QFile::remove(QDir(first).filePath(gone)));
        AppController again(o);
        again.start();
        QTRY_COMPARE(again.status(), u"ready"_s);
        QCOMPARE(again.workspace()->rootPath(), first);
        QCOMPARE(again.tabCount(), 3);
        QCOMPARE(again.currentRoute(), page(b));
        QCOMPARE(again.tabRoute(again.tabs().last().toMap().value(u"id"_s).toInt()).value(u"view"_s).toString(),
                 u"journals"_s);
        // Malformed saved tabs: one tab at home.
        again.closeVault(); // (saves them: then the broken ones)
        again.settings()->setValue(u"tabs/"_s + brulion::Vault::idForPath(first), u"{\"tabs\": [zepsute"_s);
        again.openVault(first);
        QTRY_COMPARE(again.status(), u"ready"_s);
        QCOMPARE(again.tabCount(), 1);
        QVERIFY(again.atHome());
    }

    // --route (screenshots, tests): one tab with that route; the saved tabs are left alone.
    void startRouteLeavesTheSavedTabs()
    {
        auto app = openApp(u"trasa"_s);
        app->openTab(view(u"tasks"_s));
        app->openTab(view(u"calendar"_s));
        AppController::Options o;
        o.settingsFile = app->settings()->fileName();
        o.dataDir = app->dataDir();
        o.arguments = {u"--route"_s, u"graph"_s};
        app.reset();
        {
            AppController shot(o);
            shot.start();
            QTRY_COMPARE(shot.status(), u"ready"_s);
            QCOMPARE(shot.tabCount(), 1);
            QCOMPARE(shot.currentView(), u"graph"_s);
            shot.openTab(view(u"search"_s));
        }
        o.arguments.clear();
        AppController again(o);
        again.start();
        QTRY_COMPARE(again.status(), u"ready"_s);
        QCOMPARE(again.tabCount(), 3);
        QCOMPARE(again.currentView(), u"calendar"_s);
    }

    // Settings → Application → "Start when you sign in" (Windows' Run key; here INI files).
    void startAtLogin()
    {
        auto app = makeApp();
        // Tests run without the default profile's names: the real Run key is never written.
#ifdef Q_OS_WIN
        QCOMPARE(app->autostartAvailability(), u"profile"_s);
#else
        QCOMPARE(app->autostartAvailability(), u"unsupported"_s);
#endif
        QVERIFY(!app->startAtLogin());

        QSettings run(m_tmp.filePath(u"run-%1.ini"_s.arg(++m_counter)), QSettings::IniFormat);
        QSettings approved(m_tmp.filePath(u"approved-%1.ini"_s.arg(m_counter)), QSettings::IniFormat);
        const QString exe = u"C:/Users/Łucja Żółć/AppData/Local/Programs/Brulion/brulion.exe"_s;
        QSignalSpy changed(app.get(), &AppController::startAtLoginChanged);
        QSignalSpy toasts(app.get(), &AppController::toastRequested);
        app->setAutostart(std::make_unique<brulion::platform::Autostart>(&run, &approved, exe));
        QCOMPARE(app->autostartAvailability(), u"available"_s);
        QCOMPARE(changed.size(), 1);

        app->setStartAtLogin(true);
        QVERIFY(app->startAtLogin());
        QCOMPARE(run.value(u"Brulion"_s).toString(), brulion::platform::autostartCommand(exe));
        QCOMPARE(changed.size(), 2);
        app->setStartAtLogin(true); // no change, no signal
        QCOMPARE(changed.size(), 2);
        app->setStartAtLogin(false);
        QVERIFY(!app->startAtLogin());
        QVERIFY(!run.contains(u"Brulion"_s));
        QCOMPARE(toasts.size(), 0);

        // Not possible (a separate profile): an error toast, the switch goes back.
        app->setAutostart(std::make_unique<brulion::platform::Autostart>(
                &run, &approved, exe, brulion::platform::Autostart::Availability::SeparateProfile));
        QCOMPARE(app->autostartAvailability(), u"profile"_s);
        changed.clear();
        app->setStartAtLogin(true);
        QVERIFY(!app->startAtLogin());
        QVERIFY(!run.contains(u"Brulion"_s));
        QCOMPARE(changed.size(), 1);
        QCOMPARE(toasts.size(), 1);
        QCOMPARE(toasts.first().at(1).toString(), u"error"_s);
    }

    void commands()
    {
        auto app = openApp(u"commands"_s);
        CommandModel *model = app->commands();
        const QStringList ids = model->ids();
        QCOMPARE(QSet<QString>(ids.cbegin(), ids.cend()).size(), ids.size()); // unique
        for (const QVariant &v : model->commands()) {
            const QVariantMap c = v.toMap();
            QVERIFY(!c.value(u"title"_s).toString().isEmpty());
            QVERIFY(!c.value(u"icon"_s).toString().isEmpty());
        }
        QVERIFY(model->run(u"go.tasks"_s));
        QCOMPARE(app->currentView(), u"tasks"_s);
        QVERIFY(model->run(u"nav.back"_s));
        QVERIFY(app->atHome());
        QVERIFY(!model->run(u"page.history"_s)); // not on a page
        QSignalSpy sourceUi(app.get(), &AppController::uiActionRequested);
        QVERIFY(model->run(u"page.source"_s)); // today's journal is shown in the editor at home
        QCOMPARE(sourceUi.size(), 1);
        QCOMPARE(sourceUi.first().first().toString(), u"toggleSourceMode"_s);
        // The note mode of the page in the editor (document / outline): the editor switches it.
        QVERIFY(model->run(u"page.mode"_s));
        QCOMPARE(sourceUi.size(), 2);
        QCOMPARE(sourceUi.last().first().toString(), u"toggleNoteMode"_s);
        // A page property: the editor's add row (docs/UI.md "Page properties"), right after the mode.
        QVERIFY(model->run(u"page.addProperty"_s));
        QCOMPARE(sourceUi.size(), 3);
        QCOMPARE(sourceUi.last().first().toString(), u"addProperty"_s);
        QCOMPARE(ids.indexOf(u"page.addProperty"_s), ids.indexOf(u"page.mode"_s) + 1);
        // Copying links (docs/SYNTAX.md §2): the editor of the page or day copies them.
        for (const auto &[command, action] :
             {std::pair{u"page.copyLink"_s, u"copyLink:page"_s}, std::pair{u"block.copyRef"_s, u"copyLink:blockRef"_s},
              std::pair{u"block.copyLink"_s, u"copyLink:blockLink"_s},
              std::pair{u"heading.copyLink"_s, u"copyLink:heading"_s}}) {
            QVERIFY(ids.contains(command));
            QVERIFY(model->run(command));
            QCOMPARE(sourceUi.last().first().toString(), action);
        }
        // The note as QR codes (docs/UI.md "QR code"): the editor of the page or day opens them.
        QCOMPARE(ids.indexOf(u"page.qrCode"_s), ids.indexOf(u"page.copyLink"_s) + 1);
        QVERIFY(model->run(u"page.qrCode"_s));
        QCOMPARE(sourceUi.last().first().toString(), u"qrCode"_s);
        const auto commandNamed = [model](const QString &id) {
            for (const QVariant &v : model->commands()) {
                if (v.toMap().value(u"id"_s).toString() == id)
                    return v.toMap();
            }
            return QVariantMap();
        };
        QCOMPARE(commandNamed(u"block.copyRef"_s).value(u"shortcut"_s).toString(), u"Ctrl+Shift+C"_s);
        // A command typed with its argument (docs/UI.md "Command palette"; docs/UX-BENCHMARK.md
        // "Round 2": a named page in 3 steps): "new page Ideas" in English, Polish, German, any
        // case and diacritics, "new page: Ideas" too; the name kept as typed.
        for (const auto &[typed, name] :
             {std::pair{u"new page Ideas"_s, u"Ideas"_s}, std::pair{u"New Page   Pomysły na weekend "_s, u"Pomysły na weekend"_s},
              std::pair{u"nowa strona Żółw"_s, u"Żółw"_s}, std::pair{u"NOWA STRONA Łąka"_s, u"Łąka"_s},
              std::pair{u"neue Seite Ideen"_s, u"Ideen"_s}, std::pair{u"new page: Ideas"_s, u"Ideas"_s}}) {
            const QVariantList rows = model->argumentRows(typed);
            QCOMPARE(rows.size(), 1);
            const QVariantMap r = rows.first().toMap();
            QCOMPARE(r.value(u"id"_s).toString(), u"page.new"_s);
            QCOMPARE(r.value(u"argument"_s).toString(), name);
            QVERIFY(r.value(u"title"_s).toString().contains(name));
            QVERIFY(!r.value(u"icon"_s).toString().isEmpty());
        }
        for (const QString &typed : {u"new page"_s, u"new page "_s, u"new pages"_s, u"new pageIdeas"_s, u"theme"_s,
                                     QString(), u"new"_s, u"new page:"_s}) {
            QVERIFY2(model->argumentRows(typed).isEmpty(), qPrintable(typed));
        }
        // The palette's start (docs/UI.md "Command palette"; UX benchmark round 3: "the opening list
        // is long"): the recent commands first, then a few by group — every id a real command.
        {
            const QVariantList groups = model->startGroups({u"theme.toggle"_s});
            QVERIFY(groups.size() >= 3);
            const QVariantMap recent = groups.first().toMap();
            QVERIFY(!recent.value(u"title"_s).toString().isEmpty());
            QCOMPARE(recent.value(u"ids"_s).toStringList(), QStringList{u"theme.toggle"_s});
            int listed = 0;
            for (const QVariant &g : groups) {
                QVERIFY(!g.toMap().value(u"title"_s).toString().isEmpty());
                for (const QString &id : g.toMap().value(u"ids"_s).toStringList()) {
                    QVERIFY2(ids.contains(id), qPrintable(id));
                    ++listed;
                }
            }
            QVERIFY(listed <= 15); // a short start, not the whole list
        }
        // The dialog's command beside the one that makes the page at once (Ctrl+N).
        QVERIFY(ids.contains(u"page.newIn"_s));
        QCOMPARE(commandNamed(u"page.new"_s).value(u"shortcut"_s).toString(), u"Ctrl+N"_s);
        QVERIFY(model->run(u"page.newIn"_s));
        QCOMPARE(sourceUi.last().first().toString(), u"newPageDialog"_s);
        QVERIFY(model->run(u"page.new"_s));
        QCOMPARE(sourceUi.last().first().toString(), u"newPage"_s);
        // The theme commands say the theme they give, and are found by "theme", "dark", "light"
        // (docs/UX-BENCHMARK.md "Round 1" gap 9); Appearance settings is a command of its own.
        {
            AppSettings *settings = app->settings();
            settings->setThemeMode(u"dark"_s);
            QCOMPARE(commandNamed(u"theme.toggle"_s).value(u"title"_s).toString(), CommandModel::tr("Switch to light theme"));
            settings->setThemeMode(u"light"_s);
            QCOMPARE(commandNamed(u"theme.toggle"_s).value(u"title"_s).toString(), CommandModel::tr("Switch to dark theme"));
            for (const QString &word : {u"theme"_s, u"dark"_s, u"light"_s, u"appearance"_s})
                QVERIFY2(commandNamed(u"theme.toggle"_s).value(u"keywords"_s).toString().contains(word), qPrintable(word));
            QVERIFY(commandNamed(u"settings.appearance"_s).value(u"keywords"_s).toString().contains(u"theme"_s));
            QVERIFY(commandNamed(u"theme.system"_s).value(u"enabled"_s).toBool());
            QVERIFY(model->run(u"theme.system"_s));
            QCOMPARE(settings->themeMode(), u"system"_s);
            QVERIFY(!commandNamed(u"theme.system"_s).value(u"enabled"_s).toBool()); // already
            QVERIFY(model->run(u"settings.appearance"_s));
            QCOMPARE(app->currentView(), u"settings"_s);
            QCOMPARE(app->currentRoute().value(u"section"_s).toString(), u"appearance"_s);
            QVERIFY(model->run(u"nav.back"_s));
            // A command without other words has none.
            QCOMPARE(commandNamed(u"block.copyRef"_s).value(u"keywords"_s).toString(), QString());
        }
        // The shortcuts' actions (ShortcutMap): the palette, then every command; each default can
        // be a shortcut and belongs to one action of its scope. The palette shows a custom one.
        {
            using brulion::shell::ShortcutMap;
            const QList<ShortcutMap::Action> actions = model->shortcutActions();
            QCOMPARE(actions.first().id, u"palette"_s);
            QCOMPARE(actions.size(), ids.size() + 1);
            QSet<QString> defaults;
            for (const ShortcutMap::Action &a : actions) {
                QVERIFY(!a.title.isEmpty());
                if (a.defaultSequence.isEmpty())
                    continue;
                QCOMPARE(ShortcutMap::normalize(a.defaultSequence), a.defaultSequence);
                QVERIFY2(!ShortcutMap::typesText(a.defaultSequence), qPrintable(a.id));
                // (Unique within a scope: Code mode's may have a key of one that is everywhere.)
                QVERIFY2(ShortcutMap::reservedIn(a.defaultSequence, a.scope).isEmpty(), qPrintable(a.id));
                const QString key = a.scope + u'|' + a.defaultSequence;
                QVERIFY2(!defaults.contains(key), qPrintable(a.defaultSequence));
                defaults.insert(key);
            }
            QCOMPARE(app->shortcuts()->sequence(u"view.focus"_s), u"F8"_s);
            QSignalSpy shortcutsChanged(model, &CommandModel::commandsChanged);
            QVERIFY(app->shortcuts()->assign(u"journal.today"_s, u"Ctrl+Alt+J"_s));
            QCOMPARE(shortcutsChanged.size(), 1);
            QCOMPARE(commandNamed(u"journal.today"_s).value(u"shortcut"_s).toString(), u"Ctrl+Alt+J"_s);
            app->shortcuts()->resetAll();
            QCOMPARE(commandNamed(u"journal.today"_s).value(u"shortcut"_s).toString(), u"Ctrl+J"_s);
            // Focus mode and typewriter scrolling are device settings the palette switches.
            QVERIFY(!app->settings()->focusMode());
            QVERIFY(model->run(u"view.focus"_s));
            QVERIFY(app->settings()->focusMode());
            QCOMPARE(commandNamed(u"view.focus"_s).value(u"title"_s).toString(), CommandModel::tr("Leave focus mode"));
            QVERIFY(model->run(u"view.focus"_s));
            QVERIFY(!app->settings()->focusMode());
            QVERIFY(model->run(u"view.typewriter"_s));
            QVERIFY(app->settings()->typewriterScrolling());
            QVERIFY(model->run(u"view.typewriter"_s));
            // Vim keys too (docs/UI.md "Vim mode").
            QVERIFY(!app->settings()->vimMode());
            QVERIFY(model->run(u"view.vim"_s));
            QVERIFY(app->settings()->vimMode());
            QCOMPARE(commandNamed(u"view.vim"_s).value(u"title"_s).toString(), CommandModel::tr("Turn off Vim keys"));
            QVERIFY(model->run(u"view.vim"_s));
            QVERIFY(!app->settings()->vimMode());
            QVERIFY(model->run(u"settings.shortcuts"_s));
            QCOMPARE(app->currentRoute().value(u"section"_s).toString(), u"shortcuts"_s);
            QVERIFY(app->back());
        }
        // Tasks (docs/SYNTAX.md §5): the timer and a dependency of the task at the cursor go to the
        // editor; "Stop task timer" only while a timer runs.
        for (const auto &[command, action] :
             {std::pair{u"task.clock"_s, u"taskClock"_s}, std::pair{u"task.addDependency"_s, u"taskDependency"_s}}) {
            QVERIFY(model->run(command));
            QCOMPARE(sourceUi.last().first().toString(), action);
        }
        QVERIFY(!commandNamed(u"task.stopClocks"_s).value(u"enabled"_s).toBool());
        QVERIFY(!model->run(u"task.stopClocks"_s));
        // Source mode: no blocks to point at — the block and heading commands are off (not a toast
        // after choosing them), the page's link stays; back to blocks, they are on again.
        QSignalSpy commandsChanged(model, &CommandModel::commandsChanged);
        app->setSourceModeShown(true);
        QCOMPARE(commandsChanged.size(), 1);
        for (const QString &command : {u"block.copyRef"_s, u"block.copyLink"_s, u"heading.copyLink"_s}) {
            QVERIFY(!commandNamed(command).value(u"enabled"_s).toBool());
            QVERIFY(!model->run(command));
        }
        QVERIFY(commandNamed(u"page.copyLink"_s).value(u"enabled"_s).toBool());
        QVERIFY(commandNamed(u"page.qrCode"_s).value(u"enabled"_s).toBool());       // the text being edited
        QVERIFY(commandNamed(u"page.source"_s).value(u"enabled"_s).toBool());       // the way back
        QVERIFY(!commandNamed(u"page.addProperty"_s).value(u"enabled"_s).toBool()); // the panel is hidden
        app->setSourceModeShown(false);
        for (const QString &command : {u"block.copyRef"_s, u"block.copyLink"_s, u"heading.copyLink"_s})
            QVERIFY(commandNamed(command).value(u"enabled"_s).toBool());
        QVERIFY(model->run(u"go.tasks"_s));
        QVERIFY(!model->run(u"page.source"_s)); // no editor there
        QVERIFY(!model->run(u"page.mode"_s));
        QVERIFY(!model->run(u"page.addProperty"_s));
        for (const QString &command :
             {u"page.copyLink"_s, u"page.qrCode"_s, u"block.copyRef"_s, u"block.copyLink"_s, u"heading.copyLink"_s}) {
            QVERIFY(!model->run(command));
            QVERIFY(!commandNamed(command).value(u"enabled"_s).toBool());
        }
        QVERIFY(model->run(u"nav.back"_s));
        QVERIFY(!model->run(u"sync.now"_s));     // no sync configured
        QVERIFY(!model->run(u"no.such"_s));
        QVERIFY(model->run(u"journal.yesterday"_s));
        QCOMPARE(app->currentRoute().value(u"date"_s).toString(), u"2026-10-13"_s);

        const QString p = app->workspace()->createPage(u"Strona"_s);
        app->openPage(p);
        QVERIFY(model->run(u"page.favorite"_s));
        QVERIFY(app->workspace()->isFavorite(p));
        QVERIFY(model->run(u"page.history"_s));
        QCOMPARE(app->currentRoute(), (QVariantMap{ { u"view"_s, u"history"_s }, { u"path"_s, p } }));

        // A picture attachment is no note: "Markdown source" switches its views (the picture ⇄
        // its text), the note mode is not offered.
        const QString picture = u"assets/łąka.svg"_s;
        QVERIFY(app->workspace()->writeFile(picture,
                                            u"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"3\"/>"_s));
        app->openPage(picture);
        QCOMPARE(app->currentRoute().value(u"path"_s).toString(), picture);
        sourceUi.clear();
        QVERIFY(!model->run(u"page.mode"_s));
        QVERIFY(model->run(u"page.source"_s));
        QCOMPARE(sourceUi.size(), 1);
        QCOMPARE(sourceUi.first().first().toString(), u"toggleSourceMode"_s);
        const auto modeEnabled = [model] {
            for (const QVariant &v : model->commands()) {
                if (v.toMap().value(u"id"_s).toString() == u"page.mode")
                    return v.toMap().value(u"enabled"_s).toBool();
            }
            return true;
        };
        QVERIFY(!modeEnabled());
        QVERIFY(!model->run(u"block.copyRef"_s)); // a picture has no blocks
        QVERIFY(!model->run(u"page.addProperty"_s)); // nor properties
        app->openPage(p);
        QVERIFY(modeEnabled());

        QSignalSpy ui(app.get(), &AppController::uiActionRequested);
        QVERIFY(model->run(u"page.new"_s));
        QVERIFY(model->run(u"theme.toggle"_s));
        QCOMPARE(ui.size(), 2);
        QCOMPARE(ui.at(1).first().toString(), u"toggleTheme"_s);

        // "New canvas" and the folder commands follow "New page"; moving and showing in the tree
        // need a page.
        const QStringList order = model->ids();
        QCOMPARE(order.mid(order.indexOf(u"page.new"_s) + 1, 5),
                 (QStringList{u"canvas.new"_s, u"folder.new"_s, u"page.move"_s, u"page.reveal"_s, u"page.trash"_s}));
        // Then the new encrypted page and the app lock's "Lock Brulion" (docs/UI.md "Encrypted notes").
        QCOMPARE(order.mid(order.indexOf(u"page.trash"_s) + 1, 2), (QStringList{u"encrypt.newPage"_s, u"app.lock"_s}));
        ui.clear();
        QVERIFY(model->run(u"folder.new"_s));
        QVERIFY(model->run(u"page.move"_s));
        QVERIFY(model->run(u"page.reveal"_s));
        QVERIFY(model->run(u"page.trash"_s));
        QCOMPARE(ui.size(), 4);
        QCOMPARE(strings(ui), (QStringList{u"newFolder"_s, u"movePage"_s, u"revealInTree"_s, u"trashPage"_s}));
        // "New canvas" makes an empty canvas file and opens it in the canvas view.
        QVERIFY(model->run(u"canvas.new"_s));
        QCOMPARE(app->currentRoute().value(u"view"_s).toString(), u"canvas"_s);
        const QString canvasPath = app->currentRoute().value(u"path"_s).toString();
        QVERIFY(canvasPath.endsWith(u".canvas"_s));
        QVERIFY(app->workspace()->exists(canvasPath));
        app->navigate({{u"view"_s, u"tasks"_s}});
        QVERIFY(model->run(u"folder.new"_s));
        QVERIFY(!model->run(u"page.move"_s));
        QVERIFY(!model->run(u"page.reveal"_s));
        QVERIFY(!model->run(u"page.trash"_s));
        app->openJournal(u"2026-10-13"_s); // a day without a note: nothing to show
        QVERIFY(!model->run(u"page.reveal"_s));
        QVERIFY(app->workspace()->writeFile(u"journals/2026-10-12.md"_s, u"- x\n"_s));
        app->openJournal(u"2026-10-12"_s);
        QVERIFY(model->run(u"page.reveal"_s));
        QVERIFY(!model->run(u"page.move"_s));
        // A journal route with only its date (the journal stream's "open as page", the calendar).
        app->navigate({{u"view"_s, u"journal"_s}, {u"date"_s, u"2026-10-12"_s}});
        QVERIFY(model->run(u"page.reveal"_s));
        QVERIFY(!model->run(u"page.move"_s));
        // A daily note opened as a page is a file like any other: shown in the tree, and moved (a
        // misfiled day can be put right).
        app->openPage(u"journals/2026-10-12.md"_s);
        QVERIFY(model->run(u"page.reveal"_s));
        QVERIFY(model->run(u"page.move"_s));

        QSignalSpy changed(model, &CommandModel::commandsChanged);
        QSignalSpy language(app.get(), &AppController::languageChanged);
        const QString before = app->settings()->language();
        QVERIFY(model->run(u"language.switch"_s));
        QVERIFY(app->settings()->language() != before);
        QCOMPARE(language.size(), 1);
        QVERIFY(changed.size() >= 1);
    }
};

QTEST_GUILESS_MAIN(TestNavigation)
#include "tst_navigation.moc"
