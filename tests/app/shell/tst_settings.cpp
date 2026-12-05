// AppSettings: defaults, validation, persistence in an INI file, recent vaults, the Nextcloud
// app password kept outside QSettings in an owner-only file, and the Nextcloud switch and server
// folder of each notebook: keyed by the notebook folder's id, the folder proposed for a notebook,
// folders another notebook syncs with, switching sync off everywhere, and the settings of 0.3.0
// and older going to the notebook they belong to; the appearance settings (accent, backgrounds,
// font families, line spacing, density, sidebar entries, bottom navigation).
#include "appsettings.h"
#include "workspacesync.h"

#include "filesystemtraits.h"
#include "text/text.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHash>
#include <QMetaProperty>
#include <QSettings>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using brulion::shell::AppSettings;

namespace {

constexpr auto kServer = "https://chmura.example.pl";

/// What the sync bookkeeping of a notebook synced with this folder of jan's account records.
QString remoteOf(const QString &folder)
{
    return u"jan@https://chmura.example.pl/remote.php/dav/files/jan/"_s + folder;
}

} // namespace

class TestSettings : public QObject {
    Q_OBJECT

    QTemporaryDir m_tmp;
    int m_n = 0;
    QString nextFile() { return m_tmp.filePath(u"s%1.ini"_s.arg(++m_n)); }

    /// Settings as 0.3.0 and older wrote them: one switch and one folder for every notebook.
    QString oldSettings(const QString &current, const QVariant &enabled = true, const QVariant &folder = u"Notatki"_s)
    {
        const QString file = nextFile();
        QSettings raw(file, QSettings::IniFormat);
        if (enabled.isValid())
            raw.setValue(u"sync/nextcloud/enabled"_s, enabled);
        if (folder.isValid())
            raw.setValue(u"sync/nextcloud/folder"_s, folder);
        raw.setValue(u"sync/nextcloud/url"_s, QString::fromLatin1(kServer));
        raw.setValue(u"sync/nextcloud/user"_s, u"jan"_s);
        if (!current.isEmpty())
            raw.setValue(u"vaults/current"_s, current);
        return file;
    }

    /// A notebook folder that exists.
    QString notebook(const QString &name)
    {
        const QString path = QDir::cleanPath(m_tmp.filePath(name));
        QDir().mkpath(path);
        return path;
    }

private Q_SLOTS:
    void initTestCase() { QVERIFY(m_tmp.isValid()); }

    /// "Save memory" (Settings → Performance): off by default — speed over memory —, kept.
    void saveMemory()
    {
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(!s.saveMemory());
            QSignalSpy changed(&s, &AppSettings::saveMemoryChanged);
            s.setSaveMemory(true);
            s.setSaveMemory(true);
            QCOMPARE(changed.size(), 1);
        }
        AppSettings again(file, m_tmp.path());
        QVERIFY(again.saveMemory());
    }

    // Atrament paused (2026-12-03, docs/ATRAMENT.md "Paused"): Qt draws the editor, the views and
    // the terminals whatever a device stored (the views were Atrament's by default, a choice made
    // on); nothing is stored or told while paused, and what was stored stays for when it resumes.
    void atramentPausedDrawsWithQt()
    {
        QVERIFY(AppSettings::atramentPaused());
        const QByteArray testViews = qgetenv("BRULION_TEST_QML_VIEWS");
        qunsetenv("BRULION_TEST_QML_VIEWS"); // (the default the app has outside the tests)
        const QString file = nextFile();
        {
            QSettings stored(file, QSettings::IniFormat);
            stored.setValue(u"views/atrament"_s, true);
            stored.setValue(u"editor/atrament"_s, true);
            stored.setValue(u"code/terminalAtrament"_s, true);
        }
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(!s.viewsAtrament());
            QVERIFY(!s.editorAtrament());
            QVERIFY(!s.terminalAtrament());
            QSignalSpy views(&s, &AppSettings::viewsAtramentChanged);
            QSignalSpy editor(&s, &AppSettings::editorAtramentChanged);
            QSignalSpy terminal(&s, &AppSettings::terminalAtramentChanged);
            s.setViewsAtrament(false);
            s.setEditorAtrament(true);
            s.setTerminalAtrament(true);
            QVERIFY(!s.viewsAtrament() && !s.editorAtrament() && !s.terminalAtrament());
            QCOMPARE(views.size() + editor.size() + terminal.size(), qsizetype(0));
        }
        QVERIFY(!AppSettings(nextFile(), m_tmp.path()).viewsAtrament()); // (a new device: Qt's too)
        QSettings stored(file, QSettings::IniFormat);
        QCOMPARE(stored.value(u"views/atrament"_s).toBool(), true); // (kept for when it resumes)
        if (testViews.isNull())
            qunsetenv("BRULION_TEST_QML_VIEWS");
        else
            qputenv("BRULION_TEST_QML_VIEWS", testViews);
    }

    void defaults()
    {
        AppSettings s(nextFile(), m_tmp.path());
        // English first whatever the system's locale; the theme follows the system's scheme (dark
        // where it states none: Theme.dark).
        QCOMPARE(s.themeMode(), u"system"_s);
        QCOMPARE(s.language(), u"en"_s);
        QVERIFY(!s.introDone());
        QVERIFY(s.newNotebookConfig().isEmpty());
        QCOMPARE(s.fontScale(), 1.0);
        QCOMPARE(s.interfaceScale(), 0.0); // "Automatic"
        QCOMPARE(s.editorFont(), u"sans"_s);
        QCOMPARE(s.editorFontSize(), 16);
        QCOMPARE(s.editorWidth(), 680);
        QVERIFY(!s.editorSourceMode());
        QVERIFY(s.currentVault().isEmpty());
        QVERIFY(s.recentVaults().isEmpty());
        QVERIFY(s.closeToTray());
        // A click on the tray icon: the tray calendar, on every desktop.
        QCOMPARE(s.trayClick(), u"calendar"_s);
        QCOMPARE(s.trayClick(), AppSettings::defaultTrayClick());
        QVERIFY(s.remindersEnabled());
        QCOMPARE(s.snoozeMinutes(), 10);
        QCOMPARE(s.alarmRingMinutes(), 10);
        QVERIFY(!s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Brulion"_s);
        QCOMPARE(s.syncIntervalMinutes(), 15);
        QVERIFY(!s.hasNextcloudPassword());
        // Appearance: today's look.
        QCOMPARE(s.accentColor(), u"coral"_s);
        QCOMPARE(s.customAccent(), QString());
        QCOMPARE(s.lightSurface(), u"paper"_s);
        QCOMPARE(s.darkSurface(), u"graphite"_s);
        QCOMPARE(s.uiFontFamily(), QString());
        QCOMPARE(s.editorFontFamily(), QString());
        QCOMPARE(s.editorMonoFamily(), QString());
        QCOMPARE(s.editorLineSpacing(), u"normal"_s);
        QCOMPARE(s.density(), u"comfortable"_s);
        QCOMPARE(s.sidebarHidden(), QStringList());
        QCOMPARE(s.sidebarSections(), (QStringList{u"pages"_s, u"favorites"_s, u"recent"_s}));
        QCOMPARE(s.bottomNavTabs(),
                 (QStringList{u"journals"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"calendar"_s}));
        QVERIFY(s.railExpands()); // the rail's names under the pointer (docs/UI.md "Sidebar")
        QVERIFY(!s.taskStatusHistory()); // docs/SYNTAX.md §5: off by default
        QVERIFY(!s.followsOutsideLinks()); // a planted link to ~/Documents is no notebook folder
    }

    void gymIsOffUntilSwitchedOn()
    {
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(!s.gymEnabled());
            // Habits and flashcards are on by default.
            QCOMPARE(s.enabledExtensions(), (QStringList{u"nawyki"_s, u"fiszki"_s}));
            QSignalSpy changed(&s, &AppSettings::gymEnabledChanged);
            s.setGymEnabled(true);
            s.setGymEnabled(true);
            QCOMPARE(changed.count(), 1);
            QCOMPARE(s.enabledExtensions(), (QStringList{u"silownia"_s, u"nawyki"_s, u"fiszki"_s}));
            QVERIFY(AppSettings::sidebarItems().contains(u"gym"_s));
            QVERIFY(AppSettings::bottomNavViews().contains(u"gym"_s));
        }
        AppSettings again(file, m_tmp.path());
        QVERIFY(again.gymEnabled());
    }

    void habitsAreOnUntilSwitchedOff()
    {
        // Habits (the built-in extension `nawyki`) were always there: on until switched off.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.habitsEnabled());
            QSignalSpy changed(&s, &AppSettings::habitsEnabledChanged);
            s.setHabitsEnabled(false);
            s.setHabitsEnabled(false);
            QCOMPARE(changed.count(), 1);
            QCOMPARE(s.enabledExtensions(), QStringList{u"fiszki"_s});
            QVERIFY(AppSettings::sidebarItems().contains(u"habits"_s));
        }
        AppSettings again(file, m_tmp.path());
        QVERIFY(!again.habitsEnabled());
        again.setHabitsEnabled(true);
        QCOMPARE(again.enabledExtensions(), (QStringList{u"nawyki"_s, u"fiszki"_s}));
    }

    void flashcards()
    {
        // Flashcards (the built-in extension `fiszki`, docs/UI.md "Flashcards"): on until switched
        // off; new cards a day, the retention and the tags of decks kept, out of range clamped, and
        // given to the extension as it takes them.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.flashcardsEnabled());
            QCOMPARE(s.flashcardsNewPerDay(), 20);
            QCOMPARE(s.flashcardsRetention(), 90);
            QCOMPARE(s.flashcardsTags(), u"flashcards, fiszki"_s);
            QSignalSpy changed(&s, &AppSettings::flashcardsSettingsChanged);
            s.setFlashcardsNewPerDay(50);
            s.setFlashcardsNewPerDay(50);
            s.setFlashcardsRetention(120);
            s.setFlashcardsTags(u"  fiszki,   słówka "_s);
            QCOMPARE(changed.count(), 3);
            QCOMPARE(s.flashcardsRetention(), 99);
            QCOMPARE(s.flashcardsSettings(), (QVariantMap{{u"tags"_s, u"fiszki, słówka"_s},
                                                          {u"newPerDay"_s, 50},
                                                          {u"retention"_s, 0.99},
                                                          {u"typeAnswer"_s, false}}));
            // Typing the answer before it is shown: off until switched on.
            QVERIFY(!s.flashcardsTypeAnswer());
            s.setFlashcardsTypeAnswer(true);
            QCOMPARE(changed.count(), 4);
            QVERIFY(s.flashcardsSettings().value(u"typeAnswer"_s).toBool());
            s.setFlashcardsTags(u"   "_s); // nothing: the defaults
            QCOMPARE(s.flashcardsTags(), u"flashcards, fiszki"_s);
            s.setFlashcardsEnabled(false);
            QVERIFY(!s.enabledExtensions().contains(u"fiszki"_s));
            QVERIFY(AppSettings::sidebarItems().contains(u"flashcards"_s));
            QVERIFY(AppSettings::bottomNavViews().contains(u"flashcards"_s));
        }
        AppSettings again(file, m_tmp.path());
        QVERIFY(!again.flashcardsEnabled());
        QCOMPARE(again.flashcardsNewPerDay(), 50);
    }

    void theModelOnTheDevice()
    {
        // The provider "On this device" and its model are kept; a model the app does not know (a
        // setting left by another version) and an unknown provider fall back to the defaults.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.aiProvider(), u"anthropic"_s);
            QCOMPARE(s.aiLocalModel(), QString()); // the default model
            QSignalSpy changed(&s, &AppSettings::aiChanged);
            s.setAiProvider(u"local"_s);
            QCOMPARE(s.aiProvider(), u"local"_s);
            s.setAiLocalModel(u"lfm3-1.7b"_s);
            QCOMPARE(s.aiLocalModel(), u"lfm3-1.7b"_s);
            QCOMPARE(changed.size(), 2);
            s.setAiLocalModel(u"lfm3-1.7b"_s);
            QCOMPARE(changed.size(), 2);
            // The cloud provider's model name is another setting.
            s.setAiModel(u"claude-haiku-5-5"_s);
            QCOMPARE(s.aiLocalModel(), u"lfm3-1.7b"_s);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.aiProvider(), u"local"_s);
            QCOMPARE(s.aiLocalModel(), u"lfm3-1.7b"_s);
            QCOMPARE(s.aiModel(), u"claude-haiku-5-5"_s);
            s.setAiLocalModel(u"gpt-9"_s);
            QCOMPARE(s.aiLocalModel(), QString());
            s.setAiProvider(u"skynet"_s);
            QCOMPARE(s.aiProvider(), u"anthropic"_s);
        }
        {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"ai/localModel"_s, u"a-model-of-tomorrow"_s);
            raw.setValue(u"ai/provider"_s, u"local"_s);
        }
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.aiProvider(), u"local"_s);
        QCOMPARE(s.aiLocalModel(), QString());
    }

    void theChatsNotifications()
    {
        // "Notify when the AI answers": only in the background by default; kept; anything else
        // (a setting of another version) is the default.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.aiChatNotify(), u"background"_s);
            QSignalSpy changed(&s, &AppSettings::aiChatNotifyChanged);
            s.setAiChatNotify(u"always"_s);
            QCOMPARE(s.aiChatNotify(), u"always"_s);
            s.setAiChatNotify(u"always"_s);
            QCOMPARE(changed.size(), 1);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.aiChatNotify(), u"always"_s);
            s.setAiChatNotify(u"never"_s);
            QCOMPARE(s.aiChatNotify(), u"never"_s);
            s.setAiChatNotify(u"czasem"_s);
            QCOMPARE(s.aiChatNotify(), u"background"_s);
        }
        QSettings(file, QSettings::IniFormat).setValue(u"ai/chatNotify"_s, u"głośno"_s);
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.aiChatNotify(), u"background"_s);
    }

    void theChatsAutoArchive()
    {
        // "Archive conversations untouched for": never by default; a day, 3 days, a week, 30 days
        // kept; anything else (another version's, a number of its own) is never.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.aiChatAutoArchive(), u"never"_s);
            QCOMPARE(s.aiChatAutoArchiveDays(), 0);
            QSignalSpy changed(&s, &AppSettings::aiChatAutoArchiveChanged);
            s.setAiChatAutoArchive(u"7"_s);
            s.setAiChatAutoArchive(u"7"_s);
            QCOMPARE(changed.size(), 1);
            QCOMPARE(s.aiChatAutoArchiveDays(), 7);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.aiChatAutoArchive(), u"7"_s);
            s.setAiChatAutoArchive(u"30"_s);
            QCOMPARE(s.aiChatAutoArchiveDays(), 30);
            s.setAiChatAutoArchive(u"2"_s);
            QCOMPARE(s.aiChatAutoArchive(), u"never"_s);
        }
        QSettings(file, QSettings::IniFormat).setValue(u"ai/chatAutoArchive"_s, u"tydzień"_s);
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.aiChatAutoArchiveDays(), 0);
    }

    // The layout as text (docs/NOTEBOOK-SETTINGS.md "The layout language"): printed from the
    // settings, applied back to them — the icon bar's order and groups, hidden entries, the panel's
    // sections, the bottom bar —; warnings for what does not read, the rest applied.
    void layoutAsText()
    {
        AppSettings s(nextFile(), m_tmp.path());
        QCOMPARE(s.layoutText(), u"#rail(journals, calendar, tasks, |, habits, gym, flashcards, |, allPages, tags, graph, |, search)\n"
                                 u"#panel(pages, favorites, recent)\n"
                                 u"#bottom(journals, allPages, search, tasks, calendar)\n#tabs(bar)\n"
                                 u"#more(favorite, rename, move, history, find, replace, newTab, newWindow, splitView, "
                                 u"sidePanel, otherApp, reveal, qrCode, pictureText, addProperty, ignoreTasks, noteMode, "
                                 u"noteOptions, notifications, importNotes, trash)\n"_s);
        QCOMPARE(s.railViews().first(), u"code"_s);
        QCOMPARE(s.railGroup(u"journals"_s), 0);
        QCOMPARE(s.railGroup(u"gym"_s), 1);
        QCOMPARE(s.railGroup(u"search"_s), 3);
        QSignalSpy rail(&s, &AppSettings::railOrderChanged);
        const QStringList warnings = s.applyLayoutText(u"// mój\n#rail(tasks, journals, |, search, -graph, żółw)\n"
                                                       u"#panel(recent, -favorites)\n#bottom(tasks, journals, search, calendar, graph)\n"_s);
        QCOMPARE(warnings, QStringList{u"line 2: “żółw” is no item of rail"_s});
        QCOMPARE(rail.size(), 1);
        // (Not written: after them, in the app's order, as they were.)
        QCOMPARE(s.railViews().mid(0, 5), (QStringList{u"code"_s, u"tasks"_s, u"journals"_s, u"search"_s, u"graph"_s}));
        QCOMPARE(s.railGroup(u"tasks"_s), 0);
        QCOMPARE(s.railGroup(u"search"_s), 1);
        QCOMPARE(s.railGroup(u"calendar"_s), 2);
        QVERIFY(s.sidebarHidden().contains(u"graph"_s));
        QVERIFY(s.sidebarHidden().contains(u"favorites"_s));
        QCOMPARE(s.sidebarSections().mid(0, 2), (QStringList{u"recent"_s, u"favorites"_s}));
        QCOMPARE(s.bottomNavTabs(), (QStringList{u"tasks"_s, u"journals"_s, u"search"_s, u"calendar"_s, u"graph"_s}));
        // Printed back: what was applied.
        QVERIFY(s.layoutText().startsWith(u"#rail(tasks, journals, |, search, -graph, |, calendar"_s));
        QVERIFY(s.layoutText().contains(u"#panel(recent, -favorites, pages)"_s));
        // The "More" menu's entries hidden (its order is the app's); kept, printed.
        QVERIFY(s.moreShown(u"qrCode"_s));
        QSignalSpy more(&s, &AppSettings::moreHiddenChanged);
        QVERIFY(s.applyLayoutText(u"#more(-qrCode, favorite, -history)"_s).isEmpty());
        QVERIFY(!s.moreShown(u"qrCode"_s) && !s.moreShown(u"history"_s) && s.moreShown(u"favorite"_s));
        QCOMPARE(more.size(), 1);
        QVERIFY(s.layoutText().contains(u"history, -history"_s) == false);
        QVERIFY(s.layoutText().contains(u"move, -history, find"_s));
        QVERIFY(!AppSettings(s.fileName(), m_tmp.path()).moreShown(u"qrCode"_s));
        QVERIFY(s.applyLayoutText(u"#more(qrCode, history)"_s).isEmpty());
        QVERIFY(s.moreShown(u"qrCode"_s) && s.moreShown(u"history"_s));
        // The tab bar hidden, then shown again; kept.
        QVERIFY(s.tabBar());
        QSignalSpy tabs(&s, &AppSettings::tabBarChanged);
        QVERIFY(s.applyLayoutText(u"#tabs(-bar)"_s).isEmpty());
        QVERIFY(!s.tabBar());
        QCOMPARE(tabs.size(), 1);
        QVERIFY(s.layoutText().contains(u"#tabs(-bar)\n"_s));
        QVERIFY(!AppSettings(s.fileName(), m_tmp.path()).tabBar());
        QVERIFY(s.applyLayoutText(u"#tabs(bar)"_s).isEmpty());
        QVERIFY(s.tabBar());
        // Shown again; a place left out keeps its own.
        QVERIFY(s.applyLayoutText(u"#rail(graph)"_s).isEmpty());
        QVERIFY(!s.sidebarHidden().contains(u"graph"_s));
        QVERIFY(s.sidebarHidden().contains(u"favorites"_s));
        // Following the notebook's layout: off by default, kept.
        QVERIFY(!s.layoutFollowsNotebook());
        QSignalSpy follows(&s, &AppSettings::layoutFollowsNotebookChanged);
        s.setLayoutFollowsNotebook(true);
        s.setLayoutFollowsNotebook(true);
        QCOMPARE(follows.size(), 1);
        QVERIFY(s.layoutFollowsNotebook());
        // The app's own order again.
        s.setRailOrder({});
        QCOMPARE(s.railGroup(u"gym"_s), 1);
    }

    void codeModeSettling()
    {
        // "Settle threads untouched for": a week by default (T3 Code's); "Remove the worktrees of
        // settled threads": never by default, merged or days; anything else never.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.codeAutoSettle(), u"7"_s);
            QCOMPARE(s.codeAutoSettleDays(), 7);
            QCOMPARE(s.codeWorktreeCleanup(), u"never"_s);
            QSignalSpy settle(&s, &AppSettings::codeAutoSettleChanged);
            QSignalSpy cleanup(&s, &AppSettings::codeWorktreeCleanupChanged);
            s.setCodeAutoSettle(u"never"_s);
            s.setCodeAutoSettle(u"never"_s);
            QCOMPARE(settle.size(), 1);
            QCOMPARE(s.codeAutoSettleDays(), 0);
            s.setCodeWorktreeCleanup(u"merged"_s);
            s.setCodeWorktreeCleanup(u"merged"_s);
            QCOMPARE(cleanup.size(), 1);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.codeAutoSettle(), u"never"_s);
            QCOMPARE(s.codeWorktreeCleanup(), u"merged"_s);
            s.setCodeWorktreeCleanup(u"30"_s);
            QCOMPARE(s.codeWorktreeCleanup(), u"30"_s);
            s.setCodeWorktreeCleanup(u"po scaleniu"_s);
            QCOMPARE(s.codeWorktreeCleanup(), u"never"_s);
            s.setCodeAutoSettle(u"3"_s);
            QCOMPARE(s.codeAutoSettleDays(), 3);
            // Worktrees untouched for so long: never by default, 30 or 90 days, nothing else.
            QCOMPARE(s.codeWorktreeIdle(), u"never"_s);
            QSignalSpy idle(&s, &AppSettings::codeWorktreeIdleChanged);
            s.setCodeWorktreeIdle(u"90"_s);
            s.setCodeWorktreeIdle(u"90"_s);
            QCOMPARE(idle.size(), 1);
            QCOMPARE(s.codeWorktreeIdleDays(), 90);
            s.setCodeWorktreeIdle(u"45"_s);
            QCOMPARE(s.codeWorktreeIdle(), u"never"_s);
            QCOMPARE(s.codeWorktreeIdleDays(), 0);
        }
        QSettings(file, QSettings::IniFormat).setValue(u"code/autoSettle"_s, u"tydzień"_s);
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.codeAutoSettleDays(), 0);
    }

    void followsOutsideLinksPersists()
    {
        // Device-local: in this device's settings, never in the synced .brulion/config.json.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QSignalSpy changed(&s, &AppSettings::followsOutsideLinksChanged);
            s.setFollowsOutsideLinks(true);
            s.setFollowsOutsideLinks(true);
            QCOMPARE(changed.count(), 1);
        }
        {
            AppSettings again(file, m_tmp.path());
            QVERIFY(again.followsOutsideLinks());
            again.setFollowsOutsideLinks(false);
        }
        QVERIFY(!AppSettings(file, m_tmp.path()).followsOutsideLinks());
    }

    void recentCommandsPersist()
    {
        // The command palette's "Recent" group: the latest first, each once, at most five.
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.recentCommands().isEmpty());
            QSignalSpy changed(&s, &AppSettings::recentCommandsChanged);
            for (const QString &id : {u"journal.today"_s, u"theme.toggle"_s, u"page.new"_s, u"go.tasks"_s,
                                      u"go.calendar"_s, u"go.search"_s, u"theme.toggle"_s})
                s.noteCommandUsed(id);
            s.noteCommandUsed(u"  "_s);
            s.noteCommandUsed(u"theme.toggle"_s); // already first: no change
            QCOMPARE(changed.count(), 7);
        }
        QCOMPARE(AppSettings(file, m_tmp.path()).recentCommands(),
                 (QStringList{u"theme.toggle"_s, u"go.search"_s, u"go.calendar"_s, u"go.tasks"_s, u"page.new"_s}));
    }

    void taskStatusHistoryPersists()
    {
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QSignalSpy changed(&s, &AppSettings::taskStatusHistoryChanged);
            s.setTaskStatusHistory(true);
            s.setTaskStatusHistory(true);
            QCOMPARE(changed.count(), 1);
        }
        AppSettings again(file, m_tmp.path());
        QVERIFY(again.taskStatusHistory());
    }

    void persistence()
    {
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            s.setCurrentVault(u"/home/łucja/Notatki"_s);
            // (Not the defaults — dark, English, black —, so the file has to keep them.)
            s.setThemeMode(u"light"_s);
            s.setLanguage(u"pl"_s);
            s.setFontScale(1.15);
            s.setReducedMotion(true);
            s.setEditorFont(u"serif"_s);
            s.setEditorFontSize(19);
            s.setEditorWidth(0);
            s.setEditorSourceMode(true);
            s.setCloseToTray(false);
            s.setTrayClick(AppSettings::defaultTrayClick() == u"calendar" ? u"window"_s : u"calendar"_s);
            s.setRemindersEnabled(false);
            s.setSnoozeMinutes(15);
            s.setAlarmRingMinutes(5);
            s.setNotifyMissed(false);
            s.setNextcloudEnabled(true);
            s.setNextcloudUrl(u"https://chmura.example.pl/"_s);
            s.setNextcloudUser(u" Łucja "_s);
            s.setNextcloudFolder(u"/Notatki/Brulion/"_s);
            s.setSyncIntervalMinutes(30);
            s.setValue(u"views/tasks/showDone"_s, true);
            s.setAccentColor(u"custom"_s);
            s.setCustomAccent(u"#A1B2C3"_s);
            s.setLightSurface(u"white"_s);
            s.setDarkSurface(u"slate"_s);
            s.setUiFontFamily(u"Łódź Sans"_s);
            s.setEditorFontFamily(u"Źródło Serif Pro"_s);
            s.setEditorMonoFamily(u"  Zażółć Mono  "_s);
            s.setEditorLineSpacing(u"relaxed"_s);
            s.setDensity(u"compact"_s);
            s.setSidebarHidden({u"graph"_s});
            s.setBottomNavTabs({u"tags"_s, u"journals"_s, u"graph"_s, u"allPages"_s});
            QSignalSpy rail(&s, &AppSettings::railExpandsChanged);
            s.setRailExpands(false);
            s.setRailExpands(false); // unchanged: no second signal
            QCOMPARE(rail.size(), 1);
        }
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.themeMode(), u"light"_s);
        QCOMPARE(s.language(), u"pl"_s);
        QCOMPARE(s.fontScale(), 1.15);
        QVERIFY(s.reducedMotion());
        QCOMPARE(s.editorFont(), u"serif"_s);
        QCOMPARE(s.editorFontSize(), 19);
        QCOMPARE(s.editorWidth(), 0); // full width
        QVERIFY(s.editorSourceMode());
        QVERIFY(!s.closeToTray());
        QCOMPARE(s.trayClick(), AppSettings::defaultTrayClick() == u"calendar" ? u"window"_s : u"calendar"_s);
        QVERIFY(!s.remindersEnabled());
        QCOMPARE(s.snoozeMinutes(), 15);
        QCOMPARE(s.alarmRingMinutes(), 5);
        QVERIFY(!s.notifyMissed());
        QVERIFY(s.nextcloudEnabled());
        QCOMPARE(s.nextcloudUrl(), u"https://chmura.example.pl"_s);
        QCOMPARE(s.nextcloudUser(), u"Łucja"_s);
        QCOMPARE(s.nextcloudFolder(), u"Notatki/Brulion"_s);
        QCOMPARE(s.syncIntervalMinutes(), 30);
        QCOMPARE(s.value(u"views/tasks/showDone"_s).toBool(), true);
        QCOMPARE(s.value(u"views/missing"_s, 7).toInt(), 7);
        QCOMPARE(s.accentColor(), u"custom"_s);
        QCOMPARE(s.customAccent(), u"#a1b2c3"_s);
        QCOMPARE(s.lightSurface(), u"white"_s);
        QCOMPARE(s.darkSurface(), u"slate"_s);
        QCOMPARE(s.uiFontFamily(), u"Łódź Sans"_s);
        QCOMPARE(s.editorFontFamily(), u"Źródło Serif Pro"_s);
        QCOMPARE(s.editorMonoFamily(), u"Zażółć Mono"_s);
        QCOMPARE(s.editorLineSpacing(), u"relaxed"_s);
        QCOMPARE(s.density(), u"compact"_s);
        QCOMPARE(s.sidebarHidden(), QStringList{u"graph"_s}); // one entry: a plain string in the file
        // Four views (as the four slots of 0.13 stored them): the fifth from the default order.
        QCOMPARE(s.bottomNavTabs(), (QStringList{u"tags"_s, u"journals"_s, u"graph"_s, u"allPages"_s, u"search"_s}));
        QVERIFY(!s.railExpands());
    }

    void appearanceValidation_data()
    {
        QTest::addColumn<QString>("property");
        QTest::addColumn<QVariant>("input");
        QTest::addColumn<QVariant>("expected");
        const auto list = [](std::initializer_list<const char16_t *> items) {
            QStringList out;
            for (const char16_t *i : items)
                out.append(QString::fromUtf16(i));
            return QVariant(out);
        };
        QTest::newRow("accent preset") << "accentColor" << QVariant(u"blue"_s) << QVariant(u"blue"_s);
        QTest::newRow("accent custom") << "accentColor" << QVariant(u"custom"_s) << QVariant(u"custom"_s);
        QTest::newRow("accent empty") << "accentColor" << QVariant(u""_s) << QVariant(u"coral"_s);
        QTest::newRow("accent Polish") << "accentColor" << QVariant(u"Czerwony"_s) << QVariant(u"coral"_s);
        QTest::newRow("accent spaces") << "accentColor" << QVariant(u"BLUE "_s) << QVariant(u"coral"_s);
        QTest::newRow("accent colour") << "accentColor" << QVariant(u"#12345"_s) << QVariant(u"coral"_s);
        QTest::newRow("custom upper") << "customAccent" << QVariant(u"#A1B2C3"_s) << QVariant(u"#a1b2c3"_s);
        QTest::newRow("custom spaces") << "customAccent" << QVariant(u" #00ff7f "_s) << QVariant(u"#00ff7f"_s);
        QTest::newRow("custom name") << "customAccent" << QVariant(u"zielony"_s) << QVariant(QString());
        QTest::newRow("custom digits") << "customAccent" << QVariant(u"#ggg000"_s) << QVariant(QString());
        QTest::newRow("custom short") << "customAccent" << QVariant(u"#abc"_s) << QVariant(QString());
        QTest::newRow("custom diacritics") << "customAccent" << QVariant(u"#ąęćźżó"_s) << QVariant(QString());
        QTest::newRow("light white") << "lightSurface" << QVariant(u"white"_s) << QVariant(u"white"_s);
        QTest::newRow("light black") << "lightSurface" << QVariant(u"black"_s) << QVariant(u"paper"_s);
        QTest::newRow("dark black") << "darkSurface" << QVariant(u"black"_s) << QVariant(u"black"_s);
        QTest::newRow("dark slate") << "darkSurface" << QVariant(u"slate"_s) << QVariant(u"slate"_s);
        QTest::newRow("dark ink") << "darkSurface" << QVariant(u"ink"_s) << QVariant(u"ink"_s);
        QTest::newRow("dark graphite") << "darkSurface" << QVariant(u"graphite"_s) << QVariant(u"graphite"_s);
        QTest::newRow("dark white") << "darkSurface" << QVariant(u"white"_s) << QVariant(u"graphite"_s);
        QTest::newRow("dark Polish") << "darkSurface" << QVariant(u"grafitowe"_s) << QVariant(u"graphite"_s);
        QTest::newRow("scale automatic") << "interfaceScale" << QVariant(0.0) << QVariant(0.0);
        QTest::newRow("scale 125 %") << "interfaceScale" << QVariant(1.25) << QVariant(1.25);
        QTest::newRow("scale between steps") << "interfaceScale" << QVariant(1.23) << QVariant(1.25);
        QTest::newRow("scale too small") << "interfaceScale" << QVariant(0.3) << QVariant(0.8);
        QTest::newRow("scale too large") << "interfaceScale" << QVariant(9.0) << QVariant(2.0);
        QTest::newRow("scale negative") << "interfaceScale" << QVariant(-1.0) << QVariant(0.0);
        QTest::newRow("font trimmed") << "uiFontFamily" << QVariant(u"  DejaVu Serif  "_s) << QVariant(u"DejaVu Serif"_s);
        QTest::newRow("font diacritics") << "editorFontFamily" << QVariant(u"Źródło Serif Pro"_s)
                                         << QVariant(u"Źródło Serif Pro"_s);
        QTest::newRow("font too long") << "editorFontFamily" << QVariant(QString(300, u'ż')) << QVariant(QString());
        QTest::newRow("font 128") << "editorMonoFamily" << QVariant(QString(128, u'ł')) << QVariant(QString(128, u'ł'));
        QTest::newRow("font newline") << "editorMonoFamily" << QVariant(u"A\nB"_s) << QVariant(QString());
        QTest::newRow("font tab") << "uiFontFamily" << QVariant(u"A\tB"_s) << QVariant(QString());
        QTest::newRow("font line separator") << "uiFontFamily" << QVariant(u"A\u2028B"_s) << QVariant(QString());
        QTest::newRow("spacing compact") << "editorLineSpacing" << QVariant(u"compact"_s) << QVariant(u"compact"_s);
        QTest::newRow("spacing unknown") << "editorLineSpacing" << QVariant(u"ciasny"_s) << QVariant(u"normal"_s);
        QTest::newRow("density compact") << "density" << QVariant(u"compact"_s) << QVariant(u"compact"_s);
        QTest::newRow("density unknown") << "density" << QVariant(u"zwarta"_s) << QVariant(u"comfortable"_s);
        QTest::newRow("sidebar dedupe") << "sidebarHidden" << list({u"graph", u"graph", u"śmieci", u"tags"})
                                        << list({u"graph", u"tags"});
        QTest::newRow("sidebar sections") << "sidebarHidden" << list({u"recent", u"favorites", u"pages"})
                                          << list({u"recent", u"favorites"});
        QTest::newRow("sidebar empty") << "sidebarHidden" << list({}) << list({});
        QTest::newRow("sections empty") << "sidebarSections" << list({})
                                        << list({u"pages", u"favorites", u"recent"});
        QTest::newRow("sections reordered") << "sidebarSections" << list({u"pages", u"recent", u"favorites"})
                                            << list({u"pages", u"recent", u"favorites"});
        QTest::newRow("sections partial") << "sidebarSections" << list({u"pages"})
                                          << list({u"pages", u"favorites", u"recent"});
        QTest::newRow("sections dedupe unknown") << "sidebarSections"
                                                 << list({u"recent", u"ulubione", u"recent", u"graph", u"favorites"})
                                                 << list({u"recent", u"favorites", u"pages"});
        QTest::newRow("tabs empty") << "bottomNavTabs" << list({})
                                    << list({u"journals", u"allPages", u"search", u"tasks", u"calendar"});
        QTest::newRow("tabs filled") << "bottomNavTabs" << list({u"tags", u"tags", u"menu", u"capture"})
                                     << list({u"tags", u"journals", u"allPages", u"search", u"tasks"});
        QTest::newRow("tabs six") << "bottomNavTabs"
                                  << list({u"graph", u"tags", u"allPages", u"tasks", u"search", u"habits"})
                                  << list({u"graph", u"tags", u"allPages", u"tasks", u"search"});
        QTest::newRow("tabs unknown") << "bottomNavTabs" << list({u"zadania", u"settings", u"graph"})
                                      << list({u"graph", u"journals", u"allPages", u"search", u"tasks"});
    }

    void appearanceValidation()
    {
        QFETCH(QString, property);
        QFETCH(QVariant, input);
        QFETCH(QVariant, expected);
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.setProperty(qPrintable(property), input));
            QCOMPARE(s.property(qPrintable(property)), expected);
        }
        // Written by hand (another version, a damaged file): read with the same rules.
        {
            QSettings raw(file, QSettings::IniFormat);
            const QMetaProperty meta = AppSettings::staticMetaObject.property(
                    AppSettings::staticMetaObject.indexOfProperty(qPrintable(property)));
            QVERIFY(meta.isValid());
            const QHash<QString, QString> keys{{u"accentColor"_s, u"ui/accent"_s},
                                               {u"customAccent"_s, u"ui/customAccent"_s},
                                               {u"lightSurface"_s, u"ui/lightSurface"_s},
                                               {u"darkSurface"_s, u"ui/darkSurface"_s},
                                               {u"uiFontFamily"_s, u"ui/fontFamily"_s},
                                               {u"editorFontFamily"_s, u"editor/fontFamily"_s},
                                               {u"editorMonoFamily"_s, u"editor/monoFamily"_s},
                                               {u"editorLineSpacing"_s, u"editor/lineSpacing"_s},
                                               {u"density"_s, u"ui/density"_s},
                                               {u"interfaceScale"_s, u"ui/interfaceScale"_s},
                                               {u"sidebarHidden"_s, u"ui/sidebar/hidden"_s},
                                               {u"sidebarSections"_s, u"ui/sidebar/sections"_s},
                                               {u"bottomNavTabs"_s, u"ui/bottomNav/tabs"_s}};
            QVERIFY(keys.contains(property));
            raw.setValue(keys.value(property), input);
        }
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.property(qPrintable(property)), expected);
    }

    /// The bottom navigation as 0.13 stored it — four slots, Menu after them: its default four
    /// (stored by a reset or a slot put back) read as today's default five; other choices keep
    /// their views and get a fifth from the default order.
    void bottomNavFromFourSlots_data()
    {
        QTest::addColumn<QStringList>("stored");
        QTest::addColumn<QStringList>("expected");
        QTest::newRow("old default")
                << QStringList{u"journals"_s, u"calendar"_s, u"search"_s, u"tasks"_s}
                << QStringList{u"journals"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"calendar"_s};
        QTest::newRow("old default reordered")
                << QStringList{u"calendar"_s, u"journals"_s, u"search"_s, u"tasks"_s}
                << QStringList{u"calendar"_s, u"journals"_s, u"search"_s, u"tasks"_s, u"allPages"_s};
        QTest::newRow("a view picked")
                << QStringList{u"journals"_s, u"calendar"_s, u"search"_s, u"habits"_s}
                << QStringList{u"journals"_s, u"calendar"_s, u"search"_s, u"habits"_s, u"allPages"_s};
        QTest::newRow("pages already there")
                << QStringList{u"allPages"_s, u"journals"_s, u"tags"_s, u"graph"_s}
                << QStringList{u"allPages"_s, u"journals"_s, u"tags"_s, u"graph"_s, u"search"_s};
    }

    void bottomNavFromFourSlots()
    {
        QFETCH(QStringList, stored);
        QFETCH(QStringList, expected);
        const QString file = nextFile();
        {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"ui/bottomNav/tabs"_s, stored);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.bottomNavTabs(), expected);
            // A slot picked from there on stores the five.
            s.setBottomNavTab(1, u"graph"_s);
        }
        AppSettings again(file, m_tmp.path());
        QCOMPARE(again.bottomNavTabs().size(), 5);
        QCOMPARE(again.bottomNavTabs().at(1), u"graph"_s);
    }

    /// The new look's nav pill (docs/ATRAMENT.md "The shell in the new look", steps 2 and 3): four
    /// destinations — Dziennik, Zadania, Szukaj, Agenci (`code`) — while the five tabs are the
    /// default (never chosen, or put back); a person's own choice keeps its first four. It follows the
    /// five (their signal).
    void navPillTabs_data()
    {
        QTest::addColumn<QStringList>("stored");
        QTest::addColumn<QStringList>("expected");
        const QStringList newLook{u"journals"_s, u"tasks"_s, u"search"_s, u"code"_s};
        QTest::newRow("never chosen") << QStringList() << newLook;
        QTest::newRow("the default stored")
                << QStringList{u"journals"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"calendar"_s} << newLook;
        QTest::newRow("the old four slots' default")
                << QStringList{u"journals"_s, u"calendar"_s, u"search"_s, u"tasks"_s} << newLook;
        QTest::newRow("chosen") << QStringList{u"graph"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"journals"_s}
                                << QStringList{u"graph"_s, u"allPages"_s, u"search"_s, u"tasks"_s};
        QTest::newRow("the default reordered")
                << QStringList{u"tasks"_s, u"journals"_s, u"allPages"_s, u"search"_s, u"calendar"_s}
                << QStringList{u"tasks"_s, u"journals"_s, u"allPages"_s, u"search"_s};
    }

    void navPillTabs()
    {
        QFETCH(QStringList, stored);
        QFETCH(QStringList, expected);
        const QString file = nextFile();
        if (!stored.isEmpty()) {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"ui/bottomNav/tabs"_s, stored);
        }
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.navPillTabs(), expected);
        QSignalSpy changed(&s, &AppSettings::bottomNavTabsChanged);
        s.setBottomNavTab(0, u"habits"_s);
        QCOMPARE(changed.size(), 1);
        QCOMPARE(s.navPillTabs(), s.bottomNavTabs().mid(0, 4));
        QCOMPARE(s.navPillTabs().first(), u"habits"_s);
        // (Agenci is the pill's, never one of the five.)
        s.setBottomNavTab(1, u"code"_s);
        QVERIFY(!s.bottomNavTabs().contains(u"code"_s));
    }

    /// The editor's text width as stored by any version: unset is today's default (680, about 85
    /// characters), the presets before 0.6.0 read as their successors (Normal 760 → 680, Narrow
    /// 640 → 600) so the setting shows the choice made; full width (0), today's presets and
    /// custom widths stay; out of range is clamped, malformed is the default.
    void editorWidthStored_data()
    {
        QTest::addColumn<QVariant>("stored");
        QTest::addColumn<int>("expected");
        QTest::newRow("unset") << QVariant() << 680;
        QTest::newRow("old Normalna") << QVariant(760) << 680;
        QTest::newRow("old Wąska") << QVariant(640) << 600;
        QTest::newRow("old Normalna as text") << QVariant(u"760"_s) << 680;
        QTest::newRow("Wąska") << QVariant(600) << 600;
        QTest::newRow("Normalna") << QVariant(680) << 680;
        QTest::newRow("Szeroka") << QVariant(960) << 960;
        QTest::newRow("Pełna") << QVariant(0) << 0;
        QTest::newRow("negative") << QVariant(-5) << 0;
        QTest::newRow("custom") << QVariant(700) << 700;
        QTest::newRow("custom 761") << QVariant(761) << 761;
        QTest::newRow("too narrow") << QVariant(200) << 480;
        QTest::newRow("too wide") << QVariant(5000) << 1600;
        QTest::newRow("malformed") << QVariant(u"szeroko"_s) << 680;
    }

    void editorWidthStored()
    {
        QFETCH(QVariant, stored);
        QFETCH(int, expected);
        const QString file = nextFile();
        if (stored.isValid()) {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"editor/maxWidth"_s, stored);
        }
        AppSettings s(file, m_tmp.path());
        QCOMPARE(s.editorWidth(), expected);
        // A preset picked again is written as it is shown.
        s.setEditorWidth(expected);
        QCOMPARE(s.editorWidth(), expected);
    }

    // The word count, focus mode, reading mode and typewriter scrolling (docs/UI.md "Statistics
    // and focus mode", "Reading mode"): defaults, kept after a restart, a stored value that is no bool gives the default;
    // the custom shortcuts' group (ShortcutMap reads it).
    void focusAndStats()
    {
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.wordCountShown());
            QVERIFY(!s.focusMode());
            QVERIFY(!s.typewriterScrolling());
            QVERIFY(!s.readingMode());
            QVERIFY(!s.vimMode()); // (Vim keys: off until asked for)
            QVERIFY(!s.pictureFrames()); // (pictures sit on the page, no frame: off until asked for)
            QSignalSpy frames(&s, &AppSettings::pictureFramesChanged);
            s.setPictureFrames(true);
            s.setPictureFrames(true);
            QCOMPARE(frames.size(), 1);
            QVERIFY(s.lightPictureBacking()); // (pictures on a light backing in a dark theme: on)
            QSignalSpy backing(&s, &AppSettings::lightPictureBackingChanged);
            s.setLightPictureBacking(false);
            s.setLightPictureBacking(false);
            QCOMPARE(backing.size(), 1);
            QVERIFY(!s.codeLineNumbers()); // (code blocks without line numbers: off until asked for)
            QSignalSpy lineNumbers(&s, &AppSettings::codeLineNumbersChanged);
            s.setCodeLineNumbers(true);
            s.setCodeLineNumbers(true);
            QCOMPARE(lineNumbers.size(), 1);
            QVERIFY(!s.terminalAtrament()); // (terminals drawn by Qt: Atrament paused, atramentPausedDrawsWithQt)
            QSignalSpy vim(&s, &AppSettings::vimModeChanged);
            s.setVimMode(true);
            s.setVimMode(true);
            QCOMPARE(vim.size(), 1);
            QSignalSpy focus(&s, &AppSettings::focusModeChanged);
            s.setFocusMode(true);
            s.setFocusMode(true);
            QCOMPARE(focus.size(), 1);
            QSignalSpy reading(&s, &AppSettings::readingModeChanged);
            s.setReadingMode(true);
            s.setReadingMode(true);
            QCOMPARE(reading.size(), 1);
            s.setTypewriterScrolling(true);
            s.setWordCountShown(false);
            s.setShortcutOverride(u"journal.today"_s, u"Ctrl+Alt+J"_s);
            s.setShortcutOverride(u"palette"_s, QString());
            s.setShortcutOverride(u"go.settings"_s, u"Ctrl+Shift+,"_s);
            s.setShortcutOverride(u"bad/id"_s, u"Ctrl+1"_s); // never a group of its own
        }
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.focusMode());
            QVERIFY(s.readingMode());
            QVERIFY(s.typewriterScrolling());
            QVERIFY(s.vimMode());
            QVERIFY(!s.wordCountShown());
            QVERIFY(s.pictureFrames()); // kept after a restart
            QVERIFY(!s.lightPictureBacking());
            QVERIFY(s.codeLineNumbers());
            QVERIFY(!s.terminalAtrament()); // (paused: not kept, atramentPausedDrawsWithQt)
            const QVariantMap shortcuts = s.shortcutOverrides();
            QCOMPARE(shortcuts.size(), 3);
            QCOMPARE(shortcuts.value(u"journal.today"_s).toString(), u"Ctrl+Alt+J"_s);
            QCOMPARE(shortcuts.value(u"palette"_s).toString(), QString());
            QCOMPARE(shortcuts.value(u"go.settings"_s).typeId(), QMetaType::QString);
            s.setShortcutOverride(u"journal.today"_s, std::nullopt);
            QCOMPARE(s.shortcutOverrides().size(), 2);
            s.clearShortcutOverrides();
            QVERIFY(s.shortcutOverrides().isEmpty());
            QVERIFY(s.focusMode()); // the other settings stay
        }
        {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"ui/focusMode"_s, u"zażółć"_s);
            raw.setValue(u"ui/readingMode"_s, u"źdźbło"_s);
            raw.setValue(u"editor/wordCountShown"_s, u"false"_s);
        }
        AppSettings s(file, m_tmp.path());
        QVERIFY(!s.focusMode());
        QVERIFY(!s.readingMode());
        QVERIFY(!s.wordCountShown());
    }

    void appearanceEdits()
    {
        AppSettings s(nextFile(), m_tmp.path());
        QSignalSpy hidden(&s, &AppSettings::sidebarHiddenChanged);
        s.setSidebarItemShown(u"graph"_s, false);
        s.setSidebarItemShown(u"graph"_s, false);
        s.setSidebarItemShown(u"recent"_s, false);
        s.setSidebarItemShown(u"kosz"_s, false);
        QCOMPARE(s.sidebarHidden(), (QStringList{u"graph"_s, u"recent"_s}));
        s.setSidebarItemShown(u"graph"_s, true);
        QCOMPARE(s.sidebarHidden(), QStringList{u"recent"_s});
        QCOMPARE(hidden.size(), 3);

        // The page sections move one step at a time; past either end or unknown: nothing.
        QSignalSpy sections(&s, &AppSettings::sidebarSectionsChanged);
        s.moveSidebarSection(u"pages"_s, 1);
        QCOMPARE(s.sidebarSections(), (QStringList{u"favorites"_s, u"pages"_s, u"recent"_s}));
        s.moveSidebarSection(u"pages"_s, 1);
        QCOMPARE(s.sidebarSections(), (QStringList{u"favorites"_s, u"recent"_s, u"pages"_s}));
        s.moveSidebarSection(u"pages"_s, 1);      // last already
        s.moveSidebarSection(u"favorites"_s, -1); // first already
        s.moveSidebarSection(u"ostatnie"_s, 1);
        s.moveSidebarSection(u"recent"_s, 0);
        QCOMPARE(s.sidebarSections(), (QStringList{u"favorites"_s, u"recent"_s, u"pages"_s}));
        s.moveSidebarSection(u"recent"_s, -5); // one step, whatever the size
        QCOMPARE(s.sidebarSections(), (QStringList{u"recent"_s, u"favorites"_s, u"pages"_s}));
        QCOMPARE(sections.size(), 3);

        // A slot takes a view; one already in another slot swaps places.
        QSignalSpy tabs(&s, &AppSettings::bottomNavTabsChanged);
        s.setBottomNavTab(4, u"graph"_s);
        QCOMPARE(s.bottomNavTabs(),
                 (QStringList{u"journals"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"graph"_s}));
        s.setBottomNavTab(0, u"graph"_s);
        QCOMPARE(s.bottomNavTabs(),
                 (QStringList{u"graph"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"journals"_s}));
        s.setBottomNavTab(5, u"tags"_s);  // no such slot
        s.setBottomNavTab(-1, u"tags"_s);
        s.setBottomNavTab(1, u"menu"_s);  // the drawer is the top bar's ☰, not a view
        s.setBottomNavTab(1, u"capture"_s); // quick capture is not a view
        s.setBottomNavTab(1, u"kalendarz"_s);
        s.setBottomNavTab(2, u"search"_s); // there already
        QCOMPARE(s.bottomNavTabs(),
                 (QStringList{u"graph"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"journals"_s}));
        QCOMPARE(tabs.size(), 2);

        // Back to the default look; the visibility of elements stays.
        s.setAccentColor(u"violet"_s);
        s.setCustomAccent(u"#123456"_s);
        s.setDarkSurface(u"black"_s);
        s.setLightSurface(u"white"_s);
        s.setUiFontFamily(u"Łato"_s);
        s.setEditorFontFamily(u"Łato"_s);
        s.setEditorMonoFamily(u"Łato Mono"_s);
        s.setEditorLineSpacing(u"compact"_s);
        s.setDensity(u"compact"_s);
        s.setFontScale(1.3);
        s.setInterfaceScale(1.5);
        s.setEditorFont(u"serif"_s);
        s.setEditorFontSize(20);
        s.setRailExpands(false);
        s.setOutlineStyle(u"lines"_s);
        QSignalSpy accent(&s, &AppSettings::accentChanged);
        QSignalSpy fonts(&s, &AppSettings::fontFamiliesChanged);
        s.resetAppearance();
        QCOMPARE(s.accentColor(), u"coral"_s);
        QCOMPARE(s.customAccent(), u"#123456"_s); // kept for "Custom…"
        QCOMPARE(s.lightSurface(), u"paper"_s);
        QCOMPARE(s.darkSurface(), u"graphite"_s);
        QCOMPARE(s.uiFontFamily(), QString());
        QCOMPARE(s.editorFontFamily(), QString());
        QCOMPARE(s.editorMonoFamily(), QString());
        QCOMPARE(s.editorLineSpacing(), u"normal"_s);
        QCOMPARE(s.density(), u"comfortable"_s);
        QCOMPARE(s.fontScale(), 1.0);
        QCOMPARE(s.interfaceScale(), 0.0); // "Automatic"
        QCOMPARE(s.editorFont(), u"sans"_s);
        QCOMPARE(s.editorFontSize(), 16);
        QVERIFY(!s.railExpands()); // the layout stays
        QCOMPARE(s.outlineStyle(), u"dots"_s);
        QCOMPARE(s.sidebarHidden(), QStringList{u"recent"_s});
        QCOMPARE(s.sidebarSections(), (QStringList{u"recent"_s, u"favorites"_s, u"pages"_s}));
        QCOMPARE(accent.size(), 1);
        QCOMPARE(fonts.size(), 3);
    }

    void newLookAndOutlineStyle()
    {
        // The new look (docs/REDESIGN.md): off by default, this device's; the editor's font never
        // chosen follows it (serif in the new look), a chosen one stays; the outline's style is
        // "dots" or "lines", anything else the default.
        AppSettings s(nextFile(), m_tmp.path());
        QVERIFY(!s.newLook());
        QCOMPARE(s.outlineStyle(), u"dots"_s);
        QCOMPARE(s.editorFont(), u"sans"_s);
        QSignalSpy look(&s, &AppSettings::newLookChanged);
        QSignalSpy font(&s, &AppSettings::editorFontChanged);
        s.setNewLook(true);
        QVERIFY(s.newLook());
        QCOMPARE(look.size(), 1);
        QCOMPARE(s.editorFont(), u"serif"_s);
        QCOMPARE(font.size(), 1);
        s.setNewLook(true);
        QCOMPARE(look.size(), 1);
        s.setEditorFont(u"sans"_s); // chosen: stays whatever the look
        s.setNewLook(false);
        s.setNewLook(true);
        QCOMPARE(s.editorFont(), u"sans"_s);
        s.resetAppearance(); // the look stays, the font is its default again
        QVERIFY(s.newLook());
        QCOMPARE(s.editorFont(), u"serif"_s);

        QSignalSpy outline(&s, &AppSettings::outlineStyleChanged);
        s.setOutlineStyle(u"lines"_s);
        QCOMPARE(s.outlineStyle(), u"lines"_s);
        s.setOutlineStyle(u"tramwaje"_s);
        QCOMPARE(s.outlineStyle(), u"dots"_s);
        QCOMPARE(outline.size(), 2);
        // Kept on disk.
        s.setOutlineStyle(u"lines"_s);
        AppSettings again(s.fileName(), m_tmp.path());
        QVERIFY(again.newLook());
        QCOMPARE(again.outlineStyle(), u"lines"_s);
    }

    void nextcloudBelongsToNotebook()
    {
        // Syncing and the server folder are the notebook's: a second notebook (or the
        // documentation) must not inherit them, or its notes would flow into the first one.
        AppSettings s(nextFile(), m_tmp.path());
        s.setCurrentVault(u"/notes/a"_s);
        s.setNextcloudUrl(u"https://chmura.example.pl"_s);
        s.setNextcloudEnabled(true);
        s.setNextcloudFolder(u"Notatki"_s);
        QVERIFY(s.nextcloudEnabled());
        QSignalSpy changed(&s, &AppSettings::nextcloudChanged);
        s.setCurrentVault(u"/notes/b"_s);
        QVERIFY(!changed.isEmpty());
        QVERIFY(!s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Brulion"_s);
        QCOMPARE(s.nextcloudUrl(), u"https://chmura.example.pl"_s); // the account is shared
        s.setNextcloudFolder(u"Zażółć"_s);
        s.setCurrentVault(u"/notes/a"_s);
        QVERIFY(s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
        s.setCurrentVault(u"/notes/b"_s);
        QCOMPARE(s.nextcloudFolder(), u"Zażółć"_s);
        QVERIFY(!s.nextcloudEnabled());
    }

    void encryptedSyncBelongsToNotebook()
    {
        // The encrypted flag and the notebook key are the notebook's: another notebook has neither;
        // the key lives in its own owner-only file, never in the settings file; turning encryption
        // off forgets it.
        const QString file = nextFile();
        AppSettings s(file, m_tmp.path());
        s.setCurrentVault(u"/notes/szyfrowany"_s);
        QVERIFY(!s.nextcloudEncrypted());
        QVERIFY(!s.hasNextcloudNotebookKey());
        const QByteArray key(32, '\x5a');
        QSignalSpy changed(&s, &AppSettings::nextcloudChanged);
        QVERIFY(s.setNextcloudNotebookKey(key));
        s.setNextcloudEncrypted(true);
        QCOMPARE(changed.size(), 2);
        QVERIFY(s.nextcloudEncrypted());
        QCOMPARE(s.nextcloudNotebookKey(), key);
        s.sync();
        QFile settingsFile(file);
        QVERIFY(settingsFile.open(QIODevice::ReadOnly));
        QVERIFY(!settingsFile.readAll().contains(key.toBase64()));
        s.setCurrentVault(u"/notes/inny"_s);
        QVERIFY(!s.nextcloudEncrypted());
        QVERIFY(s.nextcloudNotebookKey().isEmpty());
        s.setCurrentVault(u"/notes/szyfrowany"_s);
        QCOMPARE(s.nextcloudNotebookKey(), key);
        // Off, into a plain folder: the key forgotten.
        s.turnOffNextcloudEncryption(u"Notatki jawne"_s);
        QVERIFY(!s.nextcloudEncrypted());
        QVERIFY(!s.hasNextcloudNotebookKey());
        QCOMPARE(s.nextcloudFolder(), u"Notatki jawne"_s);
    }

    void deviceFolderBelongsToNotebook()
    {
        // A notebook in the app's storage and the folder of the phone it syncs with (Android: the
        // picked folder's tree URI): per notebook, one folder for one notebook.
        AppSettings s(nextFile(), m_tmp.path());
        const QString uri = u"content://com.android.externalstorage.documents/tree/primary%3ASyncthing%2FNotatki"_s;
        s.setCurrentVault(u"/data/Brulion/Folders/Notatki"_s);
        QVERIFY(!s.deviceFolderLinked());
        QSignalSpy changed(&s, &AppSettings::deviceFolderChanged);
        s.setDeviceFolderLink(s.currentVault(), {uri, u"Notatki"_s, u"primary:Syncthing/Notatki"_s});
        QCOMPARE(changed.size(), 1);
        QVERIFY(s.deviceFolderLinked());
        QCOMPARE(s.deviceFolderName(), u"Notatki"_s);
        QCOMPARE(s.deviceFolderWhere(), u"Phone storage › Syncthing/Notatki"_s);
        QCOMPARE(AppSettings::deviceFolderPlace(u"1A2B-3C4D:Notatki/Łódź"_s), u"Memory card › Notatki/Łódź"_s);
        QCOMPARE(AppSettings::deviceFolderPlace(u"/home/jan/Notatki"_s), u"/home/jan/Notatki"_s);
        QCOMPARE(AppSettings::deviceFolderPlace(QString()), QString());
        // (an absolute path: Windows puts the drive in front, "D:/data/…")
        QCOMPARE(s.deviceFolderNotebook(uri), QDir::cleanPath(QFileInfo(s.currentVault()).absoluteFilePath()));
        QVERIFY(s.deviceFolderNotebook(uri + u"2"_s).isEmpty());
        // The same link again changes nothing.
        s.setDeviceFolderLink(s.currentVault(), {uri, u"Notatki"_s, u"primary:Syncthing/Notatki"_s});
        QCOMPARE(changed.size(), 1);

        // Another notebook has none; switching back brings it again.
        s.setCurrentVault(u"/data/Brulion/Brulion"_s);
        QCOMPARE(changed.size(), 2);
        QVERIFY(!s.deviceFolderLinked());
        s.setCurrentVault(u"/data/Brulion/Folders/Notatki"_s);
        QVERIFY(s.deviceFolderLinked());

        // Kept in the file.
        {
            AppSettings again(s.fileName(), m_tmp.path());
            QCOMPARE(again.deviceFolderLink(u"/data/Brulion/Folders/Notatki"_s).address, uri);
        }
        s.setDeviceFolderLink(s.currentVault(), {});
        QVERIFY(!s.deviceFolderLinked());
        QVERIFY(s.deviceFolderNotebook(uri).isEmpty());
        // Without a notebook nothing is linked.
        s.setDeviceFolderLink(QString(), {uri, u"x"_s, QString()});
        QVERIFY(s.deviceFolderNotebook(uri).isEmpty());
    }

    void nextcloudNeedsANotebook()
    {
        // With no notebook open (the start screen) nothing syncs and nothing can be switched on;
        // the settings of 0.3.0 still waiting for their notebook are not read either.
        const QString file = oldSettings(QString());
        AppSettings s(file, m_tmp.path());
        QVERIFY(s.currentVault().isEmpty());
        QVERIFY(!s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Brulion"_s);
        QSignalSpy changed(&s, &AppSettings::nextcloudChanged);
        s.setNextcloudEnabled(true);
        s.setNextcloudFolder(u"Gdzie indziej"_s);
        QVERIFY(changed.isEmpty());
        QVERIFY(!s.nextcloudEnabled());
        s.sync();
        QSettings raw(file, QSettings::IniFormat);
        QCOMPARE(raw.value(u"sync/nextcloud/enabled"_s).toBool(), true);
        QCOMPARE(raw.value(u"sync/nextcloud/folder"_s).toString(), u"Notatki"_s);
        QVERIFY(raw.childGroups().contains(u"sync"_s));
        raw.beginGroup(u"sync/nextcloud/notebooks"_s);
        QVERIFY(raw.childGroups().isEmpty());
    }

    void sharedNextcloudWaitsForItsNotebook()
    {
        // 0.3.0 synced notebook A. At the first start A is missing (an unmounted card), and the
        // user opens C: C must not take A's server folder (their notes would mix there). A gets
        // it back when it returns.
        const QString a = u"/media/karta/Notatnik A"_s;
        AppSettings s(oldSettings(a), m_tmp.path());
        QVERIFY(s.hasSharedNextcloud());
        s.recordSharedNextcloudOwner(s.currentVault()); // what AppController does at start
        QVERIFY(!s.nextcloudEnabled()); // nobody owns it yet: nothing syncs by accident

        const QString c = notebook(u"C-nowy"_s);
        s.setCurrentVault(c);
        s.notebookOpened(c, QString());
        QVERIFY(!s.nextcloudEnabled());
        QVERIFY(s.hasSharedNextcloud());
        QVERIFY(!s.hasOwnNextcloudFolder());
        // Started again later: the owner stays the one recorded first.
        s.recordSharedNextcloudOwner(c);
        s.notebookOpened(c, QString());
        QVERIFY(!s.nextcloudEnabled());

        s.setCurrentVault(a);
        QSignalSpy changed(&s, &AppSettings::nextcloudChanged);
        s.notebookOpened(a, QString());
        QCOMPARE(changed.size(), 1);
        QVERIFY(s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
        QVERIFY(!s.hasSharedNextcloud());

        // Taken over once: C, and any notebook after it, stay without sync.
        s.setCurrentVault(c);
        s.notebookOpened(c, remoteOf(u"Notatki"_s));
        QVERIFY(!s.nextcloudEnabled());
    }

    void sharedNextcloudGoesToTheSyncedNotebook_data()
    {
        QTest::addColumn<QString>("folder");
        QTest::addColumn<QString>("remote");
        QTest::addColumn<bool>("claims");
        QTest::newRow("its bookkeeping names the folder") << u"Notatki"_s << remoteOf(u"Notatki"_s) << true;
        QTest::newRow("diacritics") << u"Zażółć gęślą"_s
                                    << remoteOf(u"Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85"_s) << true;
        QTest::newRow("no folder: Brulion") << QString() << remoteOf(u"Brulion"_s) << true;
        QTest::newRow("another folder") << u"Notatki"_s << remoteOf(u"Notatki/Praca"_s) << false;
        QTest::newRow("another user") << u"Notatki"_s
                                      << u"ola@https://chmura.example.pl/remote.php/dav/files/ola/Notatki"_s << false;
        QTest::newRow("another server") << u"Notatki"_s
                                        << u"jan@https://inna.example.pl/remote.php/dav/files/jan/Notatki"_s << false;
        QTest::newRow("never synced") << u"Notatki"_s << QString() << false;
    }
    void sharedNextcloudGoesToTheSyncedNotebook()
    {
        // 0.3.0 users who quit in the documentation have no notebook to record: the notebook
        // whose sync bookkeeping names exactly the old account and folder is the synced one.
        QFETCH(QString, folder);
        QFETCH(QString, remote);
        QFETCH(bool, claims);
        AppSettings s(oldSettings(QString(), true, folder.isEmpty() ? QVariant() : QVariant(folder)), m_tmp.path());
        s.recordSharedNextcloudOwner(QString());
        const QString n = notebook(u"zsynchronizowany-%1"_s.arg(m_n));
        s.setCurrentVault(n);
        s.notebookOpened(n, remote);
        QCOMPARE(s.nextcloudEnabled(), claims);
        QCOMPARE(s.hasSharedNextcloud(), !claims);
        if (claims) {
            // Its folder is written, also the default one: it is never offered another folder.
            QVERIFY(s.hasOwnNextcloudFolder());
            QCOMPARE(s.nextcloudFolder(), folder.isEmpty() ? u"Brulion"_s : folder);
            QCOMPARE(s.proposedNextcloudFolder(), s.nextcloudFolder());
        }
    }

    void sampleNotebookTakesItsSyncBack()
    {
        // Whoever used the sample notebook as their notebook (it was current, its bookkeeping
        // names the folder) keeps syncing it; the documentation is never offered the settings
        // (AppController does not call notebookOpened() for it).
        const QString sample = notebook(u"data/Przykładowy brulion"_s);
        AppSettings s(oldSettings(sample), m_tmp.path());
        s.recordSharedNextcloudOwner(sample);
        s.setCurrentVault(sample);
        s.notebookOpened(sample, QString());
        QVERIFY(s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
    }

    void sharedFolderAlreadyTaken()
    {
        // Meanwhile another notebook here syncs with the old folder: the owner gets its folder,
        // but sync stays off — two notebooks never sync with one folder.
        const QString a = u"/media/karta/A"_s;
        AppSettings s(oldSettings(a), m_tmp.path());
        s.recordSharedNextcloudOwner(a);
        const QString c = notebook(u"C-zajęty"_s);
        s.setCurrentVault(c);
        s.setNextcloudFolder(u"notatki/"_s);
        s.setNextcloudEnabled(true);
        s.setCurrentVault(a);
        s.notebookOpened(a, QString());
        QVERIFY(!s.hasSharedNextcloud());
        QVERIFY(!s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
    }

    void notebookKeepsTheFolderItSyncedWith_data()
    {
        QTest::addColumn<QString>("remote");
        QTest::addColumn<QString>("folder");
        QTest::newRow("this account") << remoteOf(u"Notatki"_s) << u"Notatki"_s;
        QTest::newRow("nested, diacritics") << remoteOf(u"Dom/Pi%C4%99tro"_s) << u"Dom/Piętro"_s;
        QTest::newRow("another account") << u"ola@https://chmura.example.pl/remote.php/dav/files/ola/Notatki"_s
                                         << QString();
        QTest::newRow("malformed") << u"jan@"_s << QString();
        QTest::newRow("never synced") << QString() << QString();
    }
    void notebookKeepsTheFolderItSyncedWith()
    {
        // The notebook synced in 0.3.0 whose settings 0.3.1–0.3.5 gave to another notebook: when
        // the user turns sync on again, the form offers its old folder, not a new one.
        QFETCH(QString, remote);
        QFETCH(QString, folder);
        AppSettings s(nextFile(), m_tmp.path());
        s.setNextcloudUrl(QString::fromLatin1(kServer));
        s.setNextcloudUser(u"jan"_s);
        const QString n = notebook(u"dawny-%1"_s.arg(m_n));
        s.setCurrentVault(n);
        s.notebookOpened(n, remote);
        QVERIFY(!s.nextcloudEnabled());
        QCOMPARE(s.hasOwnNextcloudFolder(), !folder.isEmpty());
        QCOMPARE(s.proposedNextcloudFolder(), folder.isEmpty() ? QFileInfo(n).fileName() : folder);
        // A folder of its own is never replaced.
        s.setNextcloudFolder(u"Wybrany"_s);
        s.notebookOpened(n, remoteOf(u"Notatki"_s));
        QCOMPARE(s.nextcloudFolder(), u"Wybrany"_s);
    }

    void nextcloudRemote_data()
    {
        QTest::addColumn<QString>("url");
        QTest::addColumn<QString>("user");
        QTest::addColumn<QString>("folder");
        QTest::addColumn<QString>("remote");
        QTest::newRow("plain") << u"https://chmura.example.pl"_s << u"jan"_s << u"Notatki"_s << remoteOf(u"Notatki"_s);
        QTest::newRow("no folder") << u"chmura.example.pl/"_s << u" jan "_s << QString() << remoteOf(u"Brulion"_s);
        QTest::newRow("slashes") << u"https://chmura.example.pl"_s << u"jan"_s << u"/Notatki/Dom/"_s
                                 << remoteOf(u"Notatki/Dom"_s);
        QTest::newRow("diacritics")
                << u"https://example.pl/nextcloud/"_s << u"Łucja"_s << u"Zażółć"_s
                << u"Łucja@https://example.pl/nextcloud/remote.php/dav/files/%C5%81ucja/Za%C5%BC%C3%B3%C5%82%C4%87"_s;
        QTest::newRow("no server") << QString() << u"jan"_s << u"Notatki"_s << QString();
    }
    void nextcloudRemote()
    {
        QFETCH(QString, url);
        QFETCH(QString, user);
        QFETCH(QString, folder);
        QFETCH(QString, remote);
        QCOMPARE(brulion::shell::nextcloudRemote(url, user, folder), remote);
        if (!remote.isEmpty()) {
            const QString back = brulion::shell::nextcloudRemoteFolder(url, user, remote);
            QCOMPARE(back,
                     folder.isEmpty() ? u"Brulion"_s : QDir::cleanPath(folder).mid(folder.startsWith(u'/') ? 1 : 0));
        }
    }

    void notebookSettingsFollowTheFolder()
    {
        // One folder reached through a symlink or a relative path is one notebook: one switch
        // and folder (as it has one sync bookkeeping). Settings 0.3.1–0.3.5 wrote under the path
        // as written move to the folder's id.
        BRULION_SKIP_WITHOUT_SYMLINKS();
        const QString real = notebook(u"Dropbox/Notatnik źródłowy"_s);
        const QString link = QDir::cleanPath(m_tmp.filePath(u"Notatnik-skrót"_s));
        QVERIFY(QFile::link(real, link));
        const QString file = nextFile();
        const QString legacy = u"sync/nextcloud/notebooks/"_s + brulion::text::fnv1a64Hex(link.toUtf8());
        {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(legacy + u"/enabled"_s, true);
            raw.setValue(legacy + u"/folder"_s, u"Notatki"_s);
            raw.setValue(u"vaults/current"_s, link);
        }
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.nextcloudEnabled());
            QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
            s.setCurrentVault(real);
            QVERIFY(s.nextcloudEnabled());
            QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
            const QString cwd = QDir::currentPath();
            QVERIFY(QDir::setCurrent(m_tmp.path()));
            s.setCurrentVault(u"Dropbox/Notatnik źródłowy"_s);
            const bool relativeEnabled = s.nextcloudEnabled();
            QDir::setCurrent(cwd);
            QVERIFY(relativeEnabled);
            // Changed through one path, seen through the other.
            s.setCurrentVault(link);
            s.setNextcloudFolder(u"Notatki/Nowe"_s);
            s.setCurrentVault(real);
            QCOMPARE(s.nextcloudFolder(), u"Notatki/Nowe"_s);
        }
        QSettings raw(file, QSettings::IniFormat);
        QVERIFY(!raw.contains(legacy + u"/enabled"_s)); // moved
        raw.beginGroup(u"sync/nextcloud/notebooks"_s);
        const QStringList groups = raw.childGroups();
        QCOMPARE(groups.size(), 1);
        QCOMPARE(raw.value(groups.first() + u"/path"_s).toString(), real); // the last path written
    }

    void proposedFolder_data()
    {
        QTest::addColumn<bool>("account");
        QTest::addColumn<QString>("name");
        QTest::addColumn<QStringList>("others");
        QTest::addColumn<QString>("shared");
        QTest::addColumn<QString>("expected");
        const QStringList none;
        QTest::newRow("new account") << false << u"Praca"_s << none << QString() << u"Notatki"_s;
        QTest::newRow("new account, Notatki taken")
                << false << u"Praca"_s << QStringList{u"Notatki"_s} << QString() << u"Notatki 2"_s;
        QTest::newRow("the notebook's name")
                << true << u"Praca"_s << QStringList{u"Notatki"_s} << QString() << u"Praca"_s;
        QTest::newRow("diacritics") << true << u"Zażółć gęślą jaźń"_s << none << QString() << u"Zażółć gęślą jaźń"_s;
        QTest::newRow("characters a folder cannot have")
                << true << u"Plan: 2026*27?"_s << none << QString() << u"Plan 2026 27"_s;
        QTest::newRow("dots and spaces around") << true << u" .notatki. "_s << none << QString() << u"notatki"_s;
        QTest::newRow("nothing left") << true << u"..."_s << none << QString() << u"Notatki"_s;
        QTest::newRow("taken") << true << u"Praca"_s << QStringList{u"Praca"_s} << QString() << u"Praca 2"_s;
        QTest::newRow("taken, other case and slashes")
                << true << u"Praca"_s << QStringList{u"/praca/"_s} << QString() << u"Praca 2"_s;
        QTest::newRow("taken twice") << true << u"Praca"_s << QStringList{u"Praca"_s, u"Praca 2"_s} << QString()
                                     << u"Praca 3"_s;
        QTest::newRow("holds another notebook's folder")
                << true << u"Praca"_s << QStringList{u"Praca/Archiwum"_s} << QString() << u"Praca 2"_s;
        QTest::newRow("another notebook's default folder")
                << true << u"Brulion"_s << QStringList{QString()} << QString() << u"Brulion 2"_s;
        QTest::newRow("the old folder waiting for its notebook")
                << true << u"Notatki"_s << none << u"Notatki"_s << u"Notatki 2"_s;
    }
    void proposedFolder()
    {
        // A further notebook must not be offered a server folder another notebook has: the
        // user would accept it and both notebooks would mix there.
        QFETCH(bool, account);
        QFETCH(QString, name);
        QFETCH(QStringList, others);
        QFETCH(QString, shared);
        QFETCH(QString, expected);
        const QString file = shared.isEmpty() ? nextFile() : oldSettings(u"/media/karta/A"_s, true, shared);
        AppSettings s(file, m_tmp.path());
        if (account)
            s.setNextcloudUrl(QString::fromLatin1(kServer));
        else
            s.setNextcloudUrl(QString());
        for (qsizetype i = 0; i < others.size(); ++i) {
            s.setCurrentVault(m_tmp.filePath(u"inne-%1-%2"_s.arg(m_n).arg(i)));
            s.setNextcloudFolder(others.at(i)); // synced or not: the folder is that notebook's
        }
        s.setCurrentVault(m_tmp.filePath(u"propozycja-%1/%2"_s.arg(m_n).arg(name)));
        QVERIFY(!s.hasOwnNextcloudFolder());
        QCOMPARE(s.proposedNextcloudFolder(), expected);
        // Its own folder once it has one.
        s.setNextcloudFolder(u"Mój"_s);
        QCOMPARE(s.proposedNextcloudFolder(), u"Mój"_s);
    }

    void folderUsedByAnotherNotebook_data()
    {
        QTest::addColumn<QString>("theirs");
        QTest::addColumn<bool>("theirsOn");
        QTest::addColumn<bool>("theirsExists");
        QTest::addColumn<QString>("mine");
        QTest::addColumn<bool>("conflict");
        QTest::newRow("same folder") << u"Notatki"_s << true << true << u"Notatki"_s << true;
        QTest::newRow("other case, slashes") << u"Notatki"_s << true << true << u"/notatki/"_s << true;
        QTest::newRow("diacritics") << u"Zażółć"_s << true << true << u"ZAŻÓŁĆ"_s << true;
        QTest::newRow("inside theirs") << u"Notatki"_s << true << true << u"Notatki/Praca"_s << true;
        QTest::newRow("around theirs") << u"Notatki/Dom"_s << true << true << u"Notatki"_s << true;
        QTest::newRow("their default") << QString() << true << true << u"Brulion"_s << true;
        QTest::newRow("a similar name") << u"Notatki"_s << true << true << u"Notatki 2"_s << false;
        QTest::newRow("theirs is off") << u"Notatki"_s << false << true << u"Notatki"_s << false;
        QTest::newRow("their folder is gone") << u"Notatki"_s << true << false << u"Notatki"_s << false;
    }
    void folderUsedByAnotherNotebook()
    {
        QFETCH(QString, theirs);
        QFETCH(bool, theirsOn);
        QFETCH(bool, theirsExists);
        QFETCH(QString, mine);
        QFETCH(bool, conflict);
        AppSettings s(nextFile(), m_tmp.path());
        const QString other = m_tmp.filePath(u"ich-%1"_s.arg(m_n));
        if (theirsExists)
            QDir().mkpath(other);
        s.setCurrentVault(other);
        if (!theirs.isEmpty())
            s.setNextcloudFolder(theirs);
        s.setNextcloudEnabled(theirsOn);
        const QString me = notebook(u"mój-%1"_s.arg(m_n));
        s.setCurrentVault(me);
        QCOMPARE(s.nextcloudFolderUser(mine), conflict ? QDir::cleanPath(other) : QString());
        // Never itself, also through another path.
        s.setCurrentVault(other);
        QCOMPARE(s.nextcloudFolderUser(mine), QString());
        QCOMPARE(s.nextcloudFolderUser(mine, me), conflict ? QDir::cleanPath(other) : QString());
    }

    void disableNextcloudEverywhere()
    {
        // The account is shared: signing out (or another account) stops every notebook, also
        // the 0.3.0 switch still waiting for its notebook (its folder still goes to it).
        AppSettings s(oldSettings(u"/media/karta/A"_s), m_tmp.path());
        s.recordSharedNextcloudOwner(u"/media/karta/A"_s);
        const QStringList notebooks{notebook(u"wszędzie-1"_s), notebook(u"wszędzie-2"_s), u"/nie/ma/takiego"_s};
        for (const QString &n : notebooks) {
            s.setCurrentVault(n);
            s.setNextcloudFolder(QFileInfo(n).fileName());
            s.setNextcloudEnabled(true);
        }
        s.disableNextcloudEverywhere(true);
        QVERIFY(s.nextcloudEnabled()); // the current one, when asked
        s.setCurrentVault(notebooks.at(0));
        QVERIFY(!s.nextcloudEnabled());
        QSignalSpy changed(&s, &AppSettings::nextcloudChanged);
        s.setCurrentVault(notebooks.at(2));
        s.disableNextcloudEverywhere();
        QCOMPARE(changed.size(), 2); // the current notebook's switch changed
        for (const QString &n : notebooks) {
            s.setCurrentVault(n);
            QVERIFY(!s.nextcloudEnabled());
            QCOMPARE(s.nextcloudFolder(), QFileInfo(n).fileName());
        }
        s.setCurrentVault(u"/media/karta/A"_s);
        s.notebookOpened(u"/media/karta/A"_s, QString());
        QVERIFY(!s.nextcloudEnabled());
        QCOMPARE(s.nextcloudFolder(), u"Notatki"_s);
    }

    // The intro (IntroView): never shown again once done; never at all after an update from a
    // version without it (a notebook was opened before); its notebook settings validated.
    void intro()
    {
        const QString file = nextFile();
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(!s.introDone());
            QSignalSpy done(&s, &AppSettings::introDoneChanged);
            s.setIntroDone(true);
            s.setIntroDone(true);
            QCOMPARE(done.size(), 1);
            QSignalSpy config(&s, &AppSettings::newNotebookConfigChanged);
            s.setNewNotebookConfig({{u"journalMode"_s, u"document"_s},
                                    {u"pageMode"_s, u"outline"_s},
                                    {u"weekStartsOn"_s, 7},
                                    {u"defaultReminderTime"_s, u" 7:30 "_s},
                                    {u"journalFileFormat"_s, u"dd.MM.yyyy"_s},
                                    {u"journalsFolder"_s, u"Dziennik/Żółw"_s}}); // not the intro's
            QCOMPARE(config.size(), 1);
        }
        {
            AppSettings s(file, m_tmp.path());
            QVERIFY(s.introDone());
            const QVariantMap config = s.newNotebookConfig();
            QCOMPARE(config.size(), 5);
            QCOMPARE(config.value(u"journalMode"_s).toString(), u"document"_s);
            QCOMPARE(config.value(u"pageMode"_s).toString(), u"outline"_s);
            QCOMPARE(config.value(u"weekStartsOn"_s).toInt(), 7);
            QCOMPARE(config.value(u"defaultReminderTime"_s).toString(), u"07:30"_s);
            QCOMPARE(config.value(u"journalFileFormat"_s).toString(), u"dd.MM.yyyy"_s);
            QVERIFY(!config.contains(u"journalsFolder"_s));
            // Bad values are dropped, good ones kept.
            s.setNewNotebookConfig({{u"journalMode"_s, u"konspekt"_s},
                                    {u"weekStartsOn"_s, 3},
                                    {u"defaultReminderTime"_s, u"25:00"_s},
                                    {u"journalFileFormat"_s, u"yyyy"_s},
                                    {u"pageMode"_s, u"document"_s}});
            QCOMPARE(s.newNotebookConfig(), (QVariantMap{{u"pageMode"_s, u"document"_s}}));
            QSignalSpy cleared(&s, &AppSettings::newNotebookConfigChanged);
            s.setNewNotebookConfig({});
            QVERIFY(s.newNotebookConfig().isEmpty());
            s.setNewNotebookConfig({});
            QCOMPARE(cleared.size(), 1);
        }
        // An update: a notebook was opened before the intro existed.
        {
            AppSettings s(nextFile(), m_tmp.path());
            s.setCurrentVault(m_tmp.filePath(u"Notatnik Łucji"_s));
            QVERIFY(s.introDone());
            s.setIntroDone(false); // "Run the intro again"
            QVERIFY(!s.introDone());
        }
    }

    void validation()
    {
        AppSettings s(nextFile(), m_tmp.path());
        s.setThemeMode(u"system"_s);
        QCOMPARE(s.themeMode(), u"system"_s);
        s.setThemeMode(u"purple"_s);
        QCOMPARE(s.themeMode(), u"system"_s);
        s.setThemeMode(u"ciemny"_s);
        QCOMPARE(s.themeMode(), u"system"_s);
        s.setLanguage(u"pl"_s);
        QCOMPARE(s.language(), u"pl"_s);
        s.setLanguage(u"de"_s);
        QCOMPARE(s.language(), u"de"_s);
        s.setLanguage(u"fr"_s);
        QCOMPARE(s.language(), u"en"_s);
        s.setLanguage(u"polski"_s);
        QCOMPARE(s.language(), u"en"_s);
        s.setFontScale(5);
        QCOMPARE(s.fontScale(), 1.4);
        s.setFontScale(0.1);
        QCOMPARE(s.fontScale(), 0.85);
        s.setEditorFont(u"comic"_s);
        QCOMPARE(s.editorFont(), u"sans"_s);
        s.setEditorFontSize(100);
        QCOMPARE(s.editorFontSize(), 28);
        s.setEditorWidth(100);
        QCOMPARE(s.editorWidth(), 480);
        s.setEditorWidth(1601);
        QCOMPARE(s.editorWidth(), 1600);
        s.setSnoozeMinutes(0);
        QCOMPARE(s.snoozeMinutes(), 1);
        s.setAlarmRingMinutes(600);
        QCOMPARE(s.alarmRingMinutes(), 60);
        s.setSyncIntervalMinutes(-5);
        QCOMPARE(s.syncIntervalMinutes(), 0);
    }

    void trayClick_data()
    {
        QTest::addColumn<QString>("stored");
        QTest::addColumn<QString>("expected"); // "" = the platform's default
        QTest::newRow("window") << u"window"_s << u"window"_s;
        QTest::newRow("calendar") << u"calendar"_s << u"calendar"_s;
        QTest::newRow("po polsku") << u"kalendarz"_s << QString();
        QTest::newRow("wielka litera") << u"Calendar"_s << QString();
        QTest::newRow("pusta") << QString() << QString();
        QTest::newRow("spacje") << u" window "_s << QString();
        QTest::newRow("zażółć") << u"zażółć"_s << QString();
    }

    void trayClick()
    {
        QFETCH(QString, stored);
        QFETCH(QString, expected);
        const QString want = expected.isEmpty() ? AppSettings::defaultTrayClick() : expected;
        // A value in the file (an older or newer version, a hand edit) reads as a valid one.
        const QString file = nextFile();
        {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"app/trayClick"_s, stored);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.trayClick(), want);
        }
        // Set from QML: an unknown value stores the default; signals only on a change.
        AppSettings s(nextFile(), m_tmp.path());
        QSignalSpy changed(&s, &AppSettings::trayClickChanged);
        s.setTrayClick(stored);
        QCOMPARE(s.trayClick(), want);
        QCOMPARE(changed.size(), want == AppSettings::defaultTrayClick() ? 0 : 1);
        s.setTrayClick(want);
        QCOMPARE(changed.size(), want == AppSettings::defaultTrayClick() ? 0 : 1);
    }

    void chatToolCalls_data()
    {
        QTest::addColumn<QString>("stored");
        QTest::addColumn<QString>("expected");
        QTest::newRow("folded") << u"folded"_s << u"folded"_s;
        QTest::newRow("all") << u"all"_s << u"all"_s;
        QTest::newRow("hide finished") << u"hideFinished"_s << u"hideFinished"_s;
        QTest::newRow("hide all") << u"hideAll"_s << u"hideAll"_s;
        QTest::newRow("po polsku") << u"zwinięte"_s << u"folded"_s;
        QTest::newRow("small letters") << u"hidefinished"_s << u"folded"_s;
        QTest::newRow("capital") << u"Folded"_s << u"folded"_s;
        QTest::newRow("empty") << QString() << u"folded"_s;
        QTest::newRow("spaces") << u" hideAll "_s << u"folded"_s;
        QTest::newRow("zażółć") << u"zażółć"_s << u"folded"_s;
    }

    void chatToolCalls()
    {
        // "Tool calls in chat" (docs/UI.md "AI agents (ACP)"): a value in the file — another
        // version's, a hand edit — reads as a valid one, the default "folded" (one line).
        QFETCH(QString, stored);
        QFETCH(QString, expected);
        const QString file = nextFile();
        {
            QSettings raw(file, QSettings::IniFormat);
            raw.setValue(u"ai/chatToolCalls"_s, stored);
        }
        {
            AppSettings s(file, m_tmp.path());
            QCOMPARE(s.chatToolCalls(), expected);
        }
        // Set from QML: an unknown value stores the default; signals only on a change; kept.
        const QString set = nextFile();
        {
            AppSettings s(set, m_tmp.path());
            QCOMPARE(s.chatToolCalls(), u"folded"_s);
            QSignalSpy changed(&s, &AppSettings::chatToolCallsChanged);
            s.setChatToolCalls(stored);
            QCOMPARE(s.chatToolCalls(), expected);
            QCOMPARE(changed.size(), expected == u"folded" ? 0 : 1);
            s.setChatToolCalls(expected);
            QCOMPARE(changed.size(), expected == u"folded" ? 0 : 1);
        }
        AppSettings again(set, m_tmp.path());
        QCOMPARE(again.chatToolCalls(), expected);
    }

    void genericValuesKeepTheirType()
    {
        // INI files store everything as text: after a restart other areas' booleans and numbers
        // come back with the type of their default (QML compares them with === and does
        // arithmetic with them). The file below is what QSettings wrote in an earlier run.
        const QString file = nextFile();
        {
            QFile ini(file);
            QVERIFY(ini.open(QIODevice::WriteOnly));
            ini.write("[ui]\nsidebar\\visible=false\n\n"
                      "[views]\ntasks\\limit=25\ntasks\\zoom=1.5\ntasks\\name=Za\xc5\xbc\xc3\xb3\xc5\x82\xc4\x87\n"
                      "tasks\\bad=du\xc5\xbco\n");
        }
        AppSettings s(file, m_tmp.path());
        const QVariant visible = s.value(u"ui/sidebar/visible"_s, true);
        QCOMPARE(visible.typeId(), QMetaType::Bool);
        QCOMPARE(visible.toBool(), false);
        const QVariant limit = s.value(u"views/tasks/limit"_s, 10);
        QCOMPARE(limit.typeId(), QMetaType::Int);
        QCOMPARE(limit.toInt(), 25);
        const QVariant zoom = s.value(u"views/tasks/zoom"_s, 1.0);
        QCOMPARE(zoom.typeId(), QMetaType::Double);
        QCOMPARE(zoom.toDouble(), 1.5);
        QCOMPARE(s.value(u"views/tasks/name"_s, QString()).toString(), u"Zażółć"_s);
        // A value that does not convert falls back to the default instead of a wrong one.
        QCOMPARE(s.value(u"views/tasks/bad"_s, 10), QVariant(10));
        // Without a default: as stored.
        QCOMPARE(s.value(u"views/tasks/name"_s).toString(), u"Zażółć"_s);
        QCOMPARE(s.value(u"views/tasks/limit"_s).toString(), u"25"_s);
    }

    void signalsOnlyOnChange()
    {
        AppSettings s(nextFile(), m_tmp.path());
        QSignalSpy theme(&s, &AppSettings::themeModeChanged);
        s.setThemeMode(u"system"_s); // the default: stored, but no change
        QCOMPARE(theme.size(), 0);
        s.setThemeMode(u"light"_s);
        s.setThemeMode(u"light"_s);
        QCOMPARE(theme.size(), 1);
        QSignalSpy nc(&s, &AppSettings::nextcloudChanged);
        s.setNextcloudUrl(u"https://a.example"_s);
        s.setNextcloudUrl(u"https://a.example/"_s); // same after normalisation
        QCOMPARE(nc.size(), 1);
        QSignalSpy accent(&s, &AppSettings::accentChanged);
        s.setAccentColor(u"coral"_s);     // the default
        s.setAccentColor(u"Purpurowy"_s); // invalid: the default again
        s.setCustomAccent(u"nie kolor"_s);
        QCOMPARE(accent.size(), 0);
        s.setCustomAccent(u"#ABCDEF"_s);
        s.setCustomAccent(u"#abcdef"_s); // same after normalisation
        QCOMPARE(accent.size(), 1);
        QSignalSpy tabs(&s, &AppSettings::bottomNavTabsChanged);
        s.setBottomNavTabs({u"journals"_s, u"allPages"_s, u"search"_s, u"tasks"_s, u"calendar"_s, u"graph"_s});
        s.setBottomNavTabs({});
        QCOMPARE(tabs.size(), 0);
        QSignalSpy value(&s, &AppSettings::valueChanged);
        s.setValue(u"x/y"_s, 1);
        s.setValue(u"x/y"_s, 1);
        QCOMPARE(value.size(), 1);
    }

    void recentVaults()
    {
        AppSettings s(nextFile(), m_tmp.path());
        QSignalSpy recent(&s, &AppSettings::recentVaultsChanged);
        QSignalSpy current(&s, &AppSettings::currentVaultChanged);
        s.addRecentVault(u"/home/ala/Notatki"_s);
        s.addRecentVault(u"/home/ala/Żółta teczka/"_s);
        s.addRecentVault(u"/home/ala/Notatki"_s); // moves to the front, no duplicate
        QCOMPARE(recent.size(), 3);
        QCOMPARE(current.size(), 3);
        QVariantList list = s.recentVaults();
        QCOMPARE(list.size(), 2);
        QCOMPARE(list.at(0).toMap().value(u"path"_s).toString(), u"/home/ala/Notatki"_s);
        QCOMPARE(list.at(1).toMap().value(u"name"_s).toString(), u"Żółta teczka"_s);
        QVERIFY(!list.at(0).toMap().value(u"lastOpened"_s).toString().isEmpty());
        QCOMPARE(s.currentVault(), u"/home/ala/Notatki"_s);
        // When it was opened by the app's clock (--now).
        s.addRecentVault(u"/home/ala/Żółta teczka"_s, QDateTime(QDate(2026, 10, 14), QTime(10, 0)));
        QCOMPARE(s.recentVaults().first().toMap().value(u"lastOpened"_s).toString(), u"2026-10-14T10:00:00"_s);

        // Twelve are kept, the oldest go.
        QCOMPARE(AppSettings::MaxRecentVaults, 12);
        for (int i = 0; i < 15; ++i)
            s.addRecentVault(u"/v/%1"_s.arg(i));
        QCOMPARE(s.recentVaults().size(), AppSettings::MaxRecentVaults);
        QCOMPARE(s.recentVaults().first().toMap().value(u"path"_s).toString(), u"/v/14"_s);
        QCOMPARE(s.recentVaults().last().toMap().value(u"path"_s).toString(), u"/v/3"_s);

        s.forgetRecentVault(u"/v/14"_s);
        QCOMPARE(s.recentVaults().first().toMap().value(u"path"_s).toString(), u"/v/13"_s);
        const auto before = recent.size();
        s.forgetRecentVault(u"/not/there"_s);
        QCOMPARE(recent.size(), before);
    }

    void passwordFile()
    {
        QTemporaryDir data;
        const QString file = nextFile();
        AppSettings s(file, data.path());
        s.setNextcloudUser(u"ala"_s); // the settings file exists and could hold it
        QSignalSpy changed(&s, &AppSettings::nextcloudPasswordChanged);
        QVERIFY(s.setNextcloudPassword(u"hasło-zażółć-123"_s));
        QVERIFY(s.hasNextcloudPassword());
        QCOMPARE(changed.size(), 1);
        QCOMPARE(s.nextcloudPassword(), u"hasło-zażółć-123"_s);
        QCOMPARE(s.passwordFile(), data.path() + u"/secrets/nextcloud-password"_s);

        // Owner-only permissions (Unix modes; on Windows the user's profile folder keeps others
        // out), and never in the settings file.
        const QFileDevice::Permissions perms = QFile::permissions(s.passwordFile());
        QVERIFY(perms & QFileDevice::ReadOwner);
        QVERIFY(perms & QFileDevice::WriteOwner);
        if (brulion::test::hasUnixPermissions()) {
            QVERIFY(!(perms
                      & (QFileDevice::ReadGroup | QFileDevice::ReadOther | QFileDevice::WriteGroup
                         | QFileDevice::WriteOther)));
            const QFileDevice::Permissions dirPerms = QFile::permissions(data.path() + u"/secrets"_s);
            QVERIFY(!(dirPerms & (QFileDevice::ReadOther | QFileDevice::ExeOther | QFileDevice::ReadGroup)));
        }
        s.sync();
        QFile ini(file);
        QVERIFY(ini.open(QIODevice::ReadOnly));
        QVERIFY(!ini.readAll().contains("123"));

        // Read back by another instance; replaced; deleted.
        AppSettings other(file, data.path());
        QCOMPARE(other.nextcloudPassword(), u"hasło-zażółć-123"_s);
        QVERIFY(s.setNextcloudPassword(u"nowe"_s));
        QCOMPARE(other.nextcloudPassword(), u"nowe"_s);
        QVERIFY(s.setNextcloudPassword(QString()));
        QVERIFY(!s.hasNextcloudPassword());
        QVERIFY(!QFile::exists(s.passwordFile()));
        QVERIFY(s.setNextcloudPassword(QString())); // deleting nothing is fine
    }

    void mcpServer()
    {
        // The remote MCP server's settings (mcpserversupervisor.h): off, port 8780, no public
        // address, writes allowed by the apps' own consent.
        QTemporaryDir data;
        const QString file = nextFile();
        AppSettings s(file, data.path());
        QVERIFY(!s.mcpServerEnabled());
        QCOMPARE(s.mcpServerPort(), 8780);
        QCOMPARE(s.mcpServerPublicUrl(), QString());
        QVERIFY(!s.mcpServerReadOnly());
        QVERIFY(!s.hasMcpServerPassword());
        QSignalSpy changed(&s, &AppSettings::mcpServerChanged);
        s.setMcpServerEnabled(true);
        s.setMcpServerEnabled(true);
        QCOMPARE(changed.size(), 1);
        // A port out of 1024 … 65535 is not taken.
        s.setMcpServerPort(80);
        s.setMcpServerPort(70000);
        QCOMPARE(s.mcpServerPort(), 8780);
        s.setMcpServerPort(8443);
        QCOMPARE(s.mcpServerPort(), 8443);
        // The address without its trailing slashes and spaces.
        s.setMcpServerPublicUrl(u"  https://notatki.example.pl/brulion// "_s);
        QCOMPARE(s.mcpServerPublicUrl(), u"https://notatki.example.pl/brulion"_s);
        s.setMcpServerReadOnly(true);
        QCOMPARE(changed.size(), 4);
        // The password: at least 8 characters, owner-only in the app's secrets, never in the
        // settings file.
        QVERIFY(!s.setMcpServerPassword(u"krótkie"_s));
        QVERIFY(!s.hasMcpServerPassword());
        QVERIFY(s.setMcpServerPassword(u"zażółć gęślą jaźń"_s));
        QVERIFY(s.hasMcpServerPassword());
        QCOMPARE(changed.size(), 5);
        QCOMPARE(s.mcpServerPasswordFile(), data.path() + u"/secrets/mcp-password"_s);
        QFile secret(s.mcpServerPasswordFile());
        QVERIFY(secret.open(QIODevice::ReadOnly));
        QCOMPARE(QString::fromUtf8(secret.readAll()), u"zażółć gęślą jaźń"_s);
        secret.close(); // (Windows removes no file that is open.)
        if (brulion::test::hasUnixPermissions()) {
            const QFileDevice::Permissions perms = QFile::permissions(s.mcpServerPasswordFile());
            QVERIFY(!(perms & (QFileDevice::ReadGroup | QFileDevice::ReadOther | QFileDevice::WriteGroup
                               | QFileDevice::WriteOther)));
        }
        s.sync();
        QFile ini(file);
        QVERIFY(ini.open(QIODevice::ReadOnly));
        QVERIFY(!QString::fromUtf8(ini.readAll()).contains(u"gęślą"_s));
        // Kept for the next run; forgotten.
        AppSettings other(file, data.path());
        QVERIFY(other.mcpServerEnabled());
        QCOMPARE(other.mcpServerPort(), 8443);
        QVERIFY(other.mcpServerReadOnly());
        QVERIFY(other.hasMcpServerPassword());
        QVERIFY(s.setMcpServerPassword(QString()));
        QVERIFY(!s.hasMcpServerPassword());
        QVERIFY(!QFile::exists(s.mcpServerPasswordFile()));
    }
};

QTEST_GUILESS_MAIN(TestSettings)
#include "tst_settings.moc"
