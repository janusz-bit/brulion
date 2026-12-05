#include "workspace.h"

#include "attachments/documenttext.h"

#include "uilayout/uilayout.h"
#include "vault/settingsnote.h"

#include "appactivity.h"
#include "devicedirectory.h"
#include "indexworkers.h"
#include "picturesize.h"
#include "util/unicode.h"
#include "workspaceagents.h"
#include "workspacereminders.h"
#include "workspacesync.h"

#include "documentpaths.h"
#include "openurl.h"

#include "canvas/canvas.h"
#include "codeai/codeai.h"
#include "dates/dates.h"
#include "drawing/excalidrawmd.h"
#include "encryption/meld.h"
#include "index/vaultindex.h"
#include "log/categories.h"
#include "log/slowscope.h"
#include "markdown/markdown.h"
#include "notebook/capture.h"
#include "notebook/journals.h"
#include "notebook/json.h"
#include "notebook/pages.h"
#include "notebook/periodicnotes.h"
#include "notebook/session.h"
#include "text/text.h"
#include "util/paths.h"
#include "vault/vault.h"

#ifdef Q_OS_WASM
#include "wasm/wasmshell.h"
#include "wasm/wasmstorage.h"
#endif

#include <QBuffer>
#include <QDir>
#include <QElapsedTimer>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QLocale>
#include <QLoggingCategory>
#include <QMimeDatabase>
#include <QMimeType>
#include <QSet>

#include <algorithm>
#include <tuple>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::shell {

Q_LOGGING_CATEGORY(lcWorkspace, "brulion.workspace")

namespace {

/// `text`, read from `path`, comes from a file that is not UTF-8 (windows-1250 from an old editor,
/// synced in): written back, each of its other bytes would be U+FFFD, so it is left alone. The
/// bytes are read again only when the text shows such a character.
bool isNotUtf8(Vault &vault, const QString &path, const QString &text)
{
    return text.contains(QChar::ReplacementCharacter) && !vault.readBinary(path).isValidUtf8();
}

constexpr auto kFavorites = "ui/favorites"_L1;
constexpr auto kRecentPages = "ui/recentPages"_L1;
/// The sidebar's page lists in the LocalStore, each with the signal that tells of its changes.
constexpr std::pair<QLatin1StringView, void (Workspace::*)()> kPageLists[] = {
        {kFavorites, &Workspace::favoritesChanged},
        {kRecentPages, &Workspace::recentPagesChanged},
};

/// LocalStore key of a page's folded blocks.
QString foldStateKey(const QString &path)
{
    return u"ui/folds/"_s + path;
}

/// Milliseconds of indexing per event-loop turn while the index is built in the background.
constexpr int kIndexBudgetMs = 12;

/// While the index loads, its changes reach the views (EditorHost::indexChanged) at most this
/// often — the first merge's at once, then the merges of each interval together, and the rest
/// when the index is complete (docs/PERFORMANCE.md, L1b).
constexpr int kLoadNotifyMs = 250;

/// Interval of the repeating timer that runs the index chunks. In the browser it must not be 0:
/// Qt 6.11's single-threaded WebAssembly event dispatcher re-arms its browser timeout only after
/// it fired a timer with a non-zero interval, so a repeating 0 ms timer fires once and then holds
/// back every Qt timer until another timer starts or stops or input arrives — the index stood
/// still until the user moved the mouse (docs/WEB.md). Browsers make back-to-back timeouts wait
/// 4 ms anyway.
#ifdef Q_OS_WASM
constexpr int kIndexIntervalMs = 1;
#else
constexpr int kIndexIntervalMs = 0;
#endif

QVariantMap pageEntry(const QString &path)
{
    return {{u"path"_s, path}, {u"title"_s, paths::pageTitle(path)}};
}

QString lineOf(const QString &text)
{
    QString out = text.simplified();
    if (out.size() > 300)
        out = out.left(299) + u'…';
    return out;
}

/// The entries (pageEntry()) of the pages of `list` the vault still has.
QVariantList existingPageEntries(const Vault &vault, const QStringList &list)
{
    QVariantList out;
    for (const QString &path : list) {
        if (vault.exists(path))
            out.append(pageEntry(path));
    }
    return out;
}

/// Block `index` of `note`; nullptr when there is no such note or block.
const Block *blockAt(const ParsedNote *note, qsizetype index)
{
    return note && index >= 0 && index < note->blocks.size() ? &note->blocks.at(index) : nullptr;
}

/// A file's version in the URLs that show it (Qt's pixmap cache keys by the URL).
QString statVersion(const FileStat &st)
{
    return QString::number(st.mtime) + u'-' + QString::number(st.size);
}

QString percentEncoded(const QString &text)
{
    return QString::fromLatin1(QUrl::toPercentEncoding(text));
}

/// The name of a picked or pasted file, without its folders (also Windows' ones).
QString pickedFileName(const QString &fileName)
{
    return paths::basename(QString(fileName).replace(u'\\', u'/')).trimmed();
}

} // namespace

DeviceThreads *Workspace::deviceThreads() const
{
    return m_chats->agents()->devices()->threads();
}

ActiveThreads *Workspace::activeThreads() const
{
    return m_chats->agents()->devices()->activeThreads();
}

Workspace::Workspace(QObject *parent) : EditorHost(parent)
{
#ifdef Q_OS_WASM
    m_dataUrlAssets = true;
    m_webPageScheme = platform::pageScheme();
#endif
    m_indexTimer.setInterval(kIndexIntervalMs);
    connect(&m_indexTimer, &QTimer::timeout, this, &Workspace::indexChunk);
    m_loadNotifyTimer.setSingleShot(true);
    connect(&m_loadNotifyTimer, &QTimer::timeout, this, &Workspace::flushLoadChanges);
    m_impactTimer.setInterval(0);
    connect(&m_impactTimer, &QTimer::timeout, this, &Workspace::moveImpactStep);

    m_reminders = new WorkspaceReminders([this] { return now(); }, this);
    connect(m_reminders, &WorkspaceReminders::navigationRequested, this,
            [this](const QVariantMap &route) { navigate(route); });
    connect(m_reminders, &WorkspaceReminders::errorOccurred, this, &Workspace::errorOccurred);
    m_backups = new WorkspaceBackups([this] { return now(); }, this);
    m_attachments = new attachsearch::AttachmentIndexer(this);
    m_semantic = new SemanticSearch(this);
    m_extensions = new WorkspaceExtensions([this] { return now(); }, this);
    // What the app tells the user is kept (notificationcenter.h): reminders that rang, the
    // extensions' timers that ended — the chat's and the posted ones by their own code.
    m_notifications = new NotificationCenter([this] { return now(); }, this);
    m_projects = new CodeProjects(this);
    // (A deleted thread's Undo brings its pages back from the trash.)
    m_projects->setRestorer([this](const QStringList &paths) { restoreAll(paths); });
    // (A new worktree's branch named by the AI when it is set up: T3 Code's AI-made name.)
    m_projects->setBranchNamer([this](const QString &message, std::function<void(const QString &)> done) {
        return askBranchName(message, std::move(done));
    });
    connect(m_reminders, &WorkspaceReminders::fired, this, [this](const QVariantMap &n) {
        m_notifications->record(NotificationCenter::Kind::Reminder, QString(), n.value(u"title"_s).toString(),
                                n.value(u"body"_s).toString(), n.value(u"path"_s).toString());
    });
    // brulion.notify: an extension's own notification, through the centre (the user's setting, its hourly
    // count, its name in the title); `page` what a click opens.
    m_extensions->setNotifyHandler([this](const QString &id, const QString &extension, const QString &title,
                                          const QString &text, const QString &page) -> QString {
        QString open;
        if (!page.isEmpty()) {
            open = resolveLink(page, QString());
            if (open.isEmpty() || !exists(open))
                return u"no page “%1” in the notebook"_s.arg(page.left(100));
        }
        const QString why =
                m_notifications->post({NotificationCenter::Kind::Extension, id, extension, title, text, open});
        if (why == u"off")
            return u"turned off"_s;
        if (why == u"limit")
            return u"too many: at most %1 an hour"_s.arg(NotificationCenter::MaxPerHour);
        return why;
    });
    m_extensions->setNotifier([this](const QString &title, const QString &body) {
        m_reminders->showNotification(u"brulion-rest-timer"_s, title, body);
        m_notifications->record(NotificationCenter::Kind::Timer, QString(), title, body, QString());
    });
    m_extensions->setAiPictures([this](const QString &name, QString *why) { return aiPicture(name, why); });
    m_extensions->setPictureHost(this);
    m_chats = new WorkspaceChats(this, m_extensions, this);
    m_camera = new WorkspaceCamera(this, this);
    m_codeThreads = new CodeThreads(this, m_chats, this);
    connect(m_extensions, &WorkspaceExtensions::macrosChanged, this, &EditorHost::macrosChanged);
    connect(m_extensions, &WorkspaceExtensions::appRevisionChanged, this, &Workspace::followExtensionStyles);
    m_replacing = new ReplaceSession(this);
    m_encryption = new WorkspaceEncryption(this);
    m_sync = new WorkspaceSync(this);
    m_sync->setClock([this] { return now(); });
    m_github = new WorkspaceGitHub(this);
    m_git = new WorkspaceGit(this);
    m_comments = new WorkspaceComments(this);
    m_comments->setClock([this] { return now(); });
    m_github->setClock([this] { return now(); });
    m_calendars = new WorkspaceCalendars(this);
    m_calendars->setClock([this] { return now(); });
    connect(m_calendars, &WorkspaceCalendars::errorOccurred, this, &Workspace::errorOccurred);
    // The VALARMs of calendar events ring with the notes' reminders.
    m_reminders->setExtraSource([this](const QDateTime &from, const QDateTime &to) {
        return m_calendars->eventAlarmsBetween(from, to);
    });
    connect(m_calendars, &WorkspaceCalendars::eventsChanged, m_reminders, &WorkspaceReminders::extraChanged);
    m_backups->setSyncControl([this](std::function<void()> ready) { m_sync->holdSync(std::move(ready)); },
                              [this] { m_sync->releaseSync(); });
    connect(m_backups, &WorkspaceBackups::saveOpenEditors, this, &EditorHost::saveOpenEditorsRequested);
    connect(m_backups, &WorkspaceBackups::aboutToRemove, this, &EditorHost::editsDiscarded);
    connect(m_sync, &WorkspaceSync::errorOccurred, this, &Workspace::errorOccurred);
    connect(m_sync, &WorkspaceSync::foldersChanged, this,
            [this](const QStringList &paths) { notifyFolderChange(paths, false); });
    // A folder the server renamed, renamed here by the sync: its pages followed already (Vault
    // changes); the tree and an open "All pages" of the folder follow it. Nothing is rewritten:
    // the device that renamed it updated the links, and those edits arrive as downloads.
    connect(m_sync, &WorkspaceSync::folderMovedHere, this, [this](const QString &from, const QString &to) {
        notifyFolderChange({from, to}, false);
        Q_EMIT folderRenamed(from, to);
    });
    // The app's state (AppActivity: fed by the Qt app and by the entry without Qt Quick).
    connect(&platform::AppActivity::instance(), &platform::AppActivity::stateChanged, this,
            &Workspace::applicationStateChanged);
}

std::function<void()> Workspace::askBranchName(const QString &message, std::function<void(const QString &)> done)
{
    if (!m_extensions->aiSettings().usable()) {
        done(QString());
        return {};
    }
    ai::Pending pending = m_extensions->sendAi(codeai::branchName(message, m_projects->branchNaming()), [done](const ai::Reply &reply) {
        done(reply.ok ? reply.text : QString());
    });
    return [pending]() mutable { pending.stop(); };
}

Workspace::~Workspace()
{
    // Nobody may react to a workspace that is going away (the app's controller is half
    // destroyed by now): close quietly.
    m_sync->blockSignals(true);
    m_github->blockSignals(true);
    m_git->blockSignals(true);
    m_comments->blockSignals(true);
    m_calendars->blockSignals(true);
    m_reminders->blockSignals(true);
    m_backups->blockSignals(true);
    m_attachments->blockSignals(true);
    m_semantic->blockSignals(true);
    m_extensions->blockSignals(true);
    m_chats->blockSignals(true);
    m_notifications->blockSignals(true);
    blockSignals(true);
    close();
}

bool Workspace::open(const QString &rootPath, const QString &deviceStatePath, QString *error)
{
    close();
    // Before the vault writes anything there: whether this device kept state of the notebook from
    // earlier opens (History, LocalStore, the index cache) — for the check below.
    const bool knownBefore = !deviceStatePath.isEmpty() && !QDir(deviceStatePath).isEmpty();
    notebook::keepDeviceStatePrivate(deviceStatePath); // the history and the index hold the notes
    auto vault = std::make_unique<Vault>(rootPath, deviceStatePath);
    vault->setFollowsOutsideLinks(m_followsOutsideLinks); // before the first listing
    if (!vault->open(error))
        return false;
    if (m_outsideLinksCheck) {
        m_outsideLinksCheck(vault->rootPath(), knownBefore, vault->skippedOutsideLinks());
        vault->setFollowsOutsideLinks(m_followsOutsideLinks); // switched on: rescans, nobody listens yet
    }
    m_vault = std::move(vault);
    if (m_clock)
        m_vault->setClock(m_clock);
#ifdef BRULION_INDEX_THREADS
    // Editors' saves on a writer of their own: one thread (in order), normal priority — not the
    // index pool, which is busy and at low priority while a notebook is indexed.
    if (indexWorkerCount() > 0) {
        if (!m_writePool) {
            auto *pool = new QThreadPool(this);
            pool->setMaxThreadCount(1);
            pool->setObjectName(u"brulion-writer"_s);
            m_writePool = pool;
        }
        m_vault->setWriteExecutor([pool = static_cast<QThreadPool *>(m_writePool)](std::function<void()> job) {
            pool->start(std::move(job));
        });
    }
#endif
    m_index = std::make_unique<VaultIndex>(m_vault->config());
    connect(m_vault.get(), &Vault::changed, this, &Workspace::onVaultChanged);
    connect(m_vault.get(), &Vault::configChanged, this, [this] {
        m_index->setConfig(m_vault->config());
        if (m_loader)
            m_loader->configChanged();
        m_impacts = ImpactCache(); // the settings a move rebases are the new ones
        Q_EMIT configChanged();
        // The journals' folder and file names, how notes are read: every name may differ.
        bumpRevisions(true, true);
    });
    connect(m_index.get(), &VaultIndex::changed, this, &Workspace::onIndexChanged);
#ifndef Q_OS_WASM
    // Other programs (Syncthing, editors) change files: watch the folders (and the files open in
    // editors, see editorOpened()), rescan when the app comes back to the foreground
    // (applicationStateChanged()) and slowly in between, because watchers miss events now and
    // then (Android, network folders) and in-place rewrites of other files show in no folder.
    // In the browser nothing else writes to the vault (the HTML shell allows one tab), so none
    // of this is needed.
    for (auto it = m_editorFiles.cbegin(); it != m_editorFiles.cend(); ++it)
        m_vault->watchFile(it.key()); // editors that were open before this vault
    m_vault->startWatching();
    m_vault->setRescanInterval(120 * 1000);
#endif
    m_wasInactive = false;

    notebook::IndexLoader::Options loaderOptions;
    loaderOptions.firstFolder = m_vault->config().journalsFolder;
    // The index cache next to History and LocalStore. In the browser it goes to a cache mount of
    // its own (WasmStorage::indexCacheRoot(), its own IndexedDB database): a cache the quota
    // cannot take must not abort the write-back of History, sync state and settings with it.
    m_indexCachePath = deviceStatePath.isEmpty() || qEnvironmentVariableIsSet("BRULION_NO_INDEX_CACHE")
                               ? QString()
                               : QDir(deviceStatePath).filePath(u"index-cache.bin"_s);
#ifdef Q_OS_WASM
    if (!m_indexCachePath.isEmpty())
        m_indexCachePath = QDir(platform::WasmStorage::indexCacheRoot())
                                   .filePath(QFileInfo(deviceStatePath).fileName() + u"/index-cache.bin"_s);
#endif
    loaderOptions.cachePath = m_indexCachePath;
    m_loader = std::make_unique<notebook::IndexLoader>(*m_vault, *m_index, workerPool(), std::move(loaderOptions));
    connect(m_loader.get(), &notebook::IndexLoader::resultsReady, this, &Workspace::onIndexResultsReady);
    m_indexClock.start();
    m_loader->start(m_vault->files());
    m_trashCount = -1;
    m_reminders->attach(m_vault.get(), m_index.get());
    m_extensions->attach(m_vault.get(), m_index.get());
    m_notifications->attach(m_vault->store());
    m_sync->attach(m_vault.get());
    m_github->attach(m_vault.get());
    m_git->attach(m_vault.get());
    m_comments->attach(m_vault.get());
    m_calendars->attach(m_vault.get(), m_index.get());
    // (After onVaultChanged: the index knows the change by then.)
    connect(m_vault.get(), &Vault::changed, m_calendars, &WorkspaceCalendars::notifyChanges);
    {
        // Backups next to History and LocalStore: in the browser a mount of their own, as the index
        // cache's (a quota failure must not touch History or settings), and their temporary file
        // outside every mount (the storage would save it again and again while it grows).
        WorkspaceBackups::Attachment backups;
        backups.notebookName = name();
        if (!deviceStatePath.isEmpty())
            backups.defaultFolder = QDir(deviceStatePath).filePath(u"backups"_s);
        backups.pool = workerPool();
#ifdef Q_OS_WASM
        if (!deviceStatePath.isEmpty())
            backups.defaultFolder =
                    QDir(platform::WasmStorage::backupsRoot()).filePath(QFileInfo(deviceStatePath).fileName());
        backups.workFolder = QDir(QDir::tempPath()).filePath(u"brulion-backup"_s);
        const platform::WasmStorage::Estimate storage = platform::WasmStorage::estimate();
        backups.maxBytes = notebook::indexCacheBudget(storage.usage, storage.quota, 0, qint64(512) << 20);
#endif
        m_backups->attach(m_vault.get(), backups);
    }
    attachAttachments();
    m_semantic->attach(m_index.get(), m_vault->id());
    if (!m_loader->isDone())
        m_indexTimer.start();

    ++m_revision;
    Q_EMIT openChanged();
    Q_EMIT configChanged();
    Q_EMIT revisionChanged();
    bumpRevisions(true, true);
    Q_EMIT favoritesChanged();
    Q_EMIT recentPagesChanged();
    Q_EMIT indexingChanged();
    Q_EMIT indexProgressChanged();
    Q_EMIT trashChanged();
    if (!indexing())
        indexingFinished();
    return true;
}

void Workspace::close()
{
    if (!m_vault)
        return;
    // An editor's save in flight lands and is reported while everything still listens.
    m_vault->waitForWrites();
    m_preparedWrites.clear();
    const bool wasReady = ready();
    // Reminders and sync let go of the vault and the index first (a running sync is abandoned:
    // what it finished stays synced, the rest is synced next time).
    m_reminders->detach();
    m_extensions->detach();
    m_chats->reset();
    m_notifications->detach();
    m_backups->detach(); // before sync: it releases its hold there
    m_attachments->detach(); // (its worker reads the vault's files)
    m_semantic->detach(); // (it reads the index; what it has not saved yet is written now)
    m_sync->detach();
    m_github->detach();
    m_git->detach();
    m_comments->detach();
    m_calendars->detach();
    m_indexTimer.stop();
    m_loadNotifyTimer.stop();
    m_loadChangesPending = false;
    m_loadNotified.invalidate();
    cancelMoveImpact(); // its planner reads the index
    m_impacts = ImpactCache();
    const bool wasIndexing = indexing();
    // What the index cache does not have yet (written on the index pool: its owner, this
    // workspace, waits for it before the app ends).
    if (m_cacheKeeper)
        m_cacheKeeper->saveIfDirty();
    m_cacheKeeper.reset(); // before the loader, the index and the vault
    m_loader.reset();      // before the index and the vault (its workers stop after their file)
    m_trashCount = -1;
    m_dataUrls.clear();
    m_dataUrlSizes.clear();
    m_drawingPictures.clear(); // (by the paths of that notebook)
    m_pdfAsked.clear();        // (its PDFs' files)
    m_vault->stopWatching();
    disconnect(m_vault.get(), nullptr, this, nullptr);
    disconnect(m_index.get(), nullptr, this, nullptr);
    m_listCaches.reset();
    m_index.reset();
    m_vault.reset();
    m_importedCopies.clear(); // (paths of that notebook)
    ++m_revision;
    Q_EMIT openChanged();
    Q_EMIT configChanged();
    Q_EMIT revisionChanged();
    bumpRevisions(true, true);
    Q_EMIT favoritesChanged();
    Q_EMIT recentPagesChanged();
    Q_EMIT trashChanged();
    if (wasIndexing) {
        Q_EMIT indexingChanged();
        Q_EMIT indexProgressChanged();
    }
    setReady(wasReady);
}

void Workspace::setFollowsOutsideLinks(bool follow)
{
    m_followsOutsideLinks = follow;
    if (m_vault)
        m_vault->setFollowsOutsideLinks(follow); // rescans: changed() updates the index
}

bool Workspace::isOpen() const
{
    return m_vault != nullptr;
}

QString Workspace::rootPath() const
{
    return m_vault ? m_vault->rootPath() : QString();
}

QString Workspace::name() const
{
    return m_vault ? QFileInfo(m_vault->rootPath()).fileName() : QString();
}

bool Workspace::isSyncthingFolder() const
{
    return m_vault && QFileInfo::exists(m_vault->rootPath() + u"/.stfolder"_s);
}

void Workspace::setClock(std::function<QDateTime()> clock)
{
    m_clock = std::move(clock);
    // Trash stamps and version history follow the same clock (tests, screenshots).
    if (m_vault)
        m_vault->setClock(m_clock);
}

QDateTime Workspace::now() const
{
    return m_clock ? m_clock() : QDateTime::currentDateTime();
}

void Workspace::setUiLanguage(const QString &language)
{
    m_language = dates::uiLanguage(language);
    m_reminders->setLanguage(m_language);
    m_sync->setLanguage(m_language);
    m_github->setLanguage(m_language);
    m_comments->setLanguage(m_language);
    m_calendars->setLanguage(m_language);
    m_backups->setLanguage(m_language);
    m_extensions->setLanguage(m_language);
}

void Workspace::setDataUrlAssets(bool on)
{
    m_dataUrlAssets = on;
    m_dataUrls.clear();
    m_dataUrlSizes.clear();
}

struct Workspace::PreparedWrite {
    quint64 ticket = 0; ///< Vault::reportingWrite() of the write
    std::optional<PreparedNote> note;
};

// ---- Index ------------------------------------------------------------------------------------

void Workspace::indexFile(const QString &path)
{
    if (!m_vault || !m_index || paths::isIgnored(path))
        return;
    if (VaultIndex::readsText(path)) { // notes and canvases
        bool ok = false;
        const QString content = m_vault->readText(path, &ok);
        if (ok)
            m_index->update(path, content);
    } else {
        m_index->update(path, QString()); // attachments are remembered by path
    }
}

void Workspace::onIndexChanged()
{
    if (m_inIndexChunk) {
        // The loader merged notes: passed on at once when nothing was for a while, else with the
        // next merges (the timer).
        m_loadChangesPending = true;
        if (!m_loadNotified.isValid() || m_loadNotified.elapsed() >= kLoadNotifyMs)
            flushLoadChanges();
        else if (!m_loadNotifyTimer.isActive())
            m_loadNotifyTimer.start(int(kLoadNotifyMs - m_loadNotified.elapsed()));
        return;
    }
    // Any other change (an edit, a file changed on disk, finishIndexing()): at once, with the
    // merges held back so far (one signal: the views read the index as it is now).
    m_loadChangesPending = false;
    m_loadNotifyTimer.stop();
    Q_EMIT indexChanged();
}

void Workspace::flushLoadChanges()
{
    m_loadNotifyTimer.stop();
    if (!m_loadChangesPending)
        return;
    m_loadChangesPending = false;
    m_loadNotified.start();
    Q_EMIT indexChanged();
}

void Workspace::indexChunk()
{
    if (!m_index || !indexing()) {
        m_indexTimer.stop();
        return;
    }
    m_inIndexChunk = true;
    const notebook::IndexLoader::Step step = m_loader->step(kIndexBudgetMs);
    m_inIndexChunk = false;
    Q_EMIT indexProgressChanged();
    switch (step) {
    case notebook::IndexLoader::Step::More: break;
    case notebook::IndexLoader::Step::Waiting: m_indexTimer.stop(); break; // onIndexResultsReady()
    case notebook::IndexLoader::Step::Done:
        m_indexTimer.stop();
        flushLoadChanges(); // the views see the whole index before `ready`
        Q_EMIT indexingChanged();
        indexingFinished();
        break;
    }
}

void Workspace::onIndexResultsReady()
{
    if (indexing() && !m_indexTimer.isActive())
        m_indexTimer.start();
}

void Workspace::finishIndexing()
{
    if (!m_index || !indexing())
        return;
    m_loader->finish();
    m_indexTimer.stop();
    Q_EMIT indexingChanged();
    Q_EMIT indexProgressChanged();
    indexingFinished();
}

notebook::IndexLoader::Stats Workspace::indexStats() const
{
    return m_loader ? m_loader->stats() : notebook::IndexLoader::Stats();
}

void Workspace::indexingFinished()
{
    if (m_indexClock.isValid()) {
        const notebook::IndexLoader::Stats stats = indexStats();
        const QString how = stats.workers > 0 ? u"parsed on %1 threads"_s.arg(stats.workers) : u"parsed in slices"_s;
        qCInfo(logging::lcIndex).noquote()
                << u"Index ready: %1 notes and %2 attachments in %3 (%4 from the cache, %5 %6)"_s
                           .arg(stats.total - stats.attachments)
                           .arg(stats.attachments)
                           .arg(logging::formatMs(m_indexClock.elapsed()))
                           .arg(stats.fromCache)
                           .arg(stats.parsed)
                           .arg(how);
        m_indexClock.invalidate();
    }
    // The index cache follows the index from now on (written soon when anything was parsed).
    if (!m_indexCachePath.isEmpty() && !m_cacheKeeper && m_loader) {
        notebook::IndexCacheKeeper::Policy policy = m_cachePolicy;
#ifdef Q_OS_WASM
        // The site's quota is shared with the notes: the cache takes at most half of what is free.
        const platform::WasmStorage::Estimate storage = platform::WasmStorage::estimate();
        policy.maxBytes = notebook::indexCacheBudget(storage.usage, storage.quota, QFileInfo(m_indexCachePath).size(),
                                                     policy.maxBytes);
#endif
        m_cacheKeeper = std::make_unique<notebook::IndexCacheKeeper>(*m_vault, *m_index, workerPool(), m_indexCachePath,
                                                                     policy);
#ifdef Q_OS_WASM
        connect(m_cacheKeeper.get(), &notebook::IndexCacheKeeper::saved, this,
                [] { platform::reportIndexCacheSaved(); });
#endif
        // The snapshot and the encoded file (as large as the notebook) are free again.
        connect(m_cacheKeeper.get(), &notebook::IndexCacheKeeper::saved, this, &Workspace::memoryFreed);
        connect(m_cacheKeeper.get(), &notebook::IndexCacheKeeper::saveFailed, this, &Workspace::memoryFreed);
        m_cacheKeeper->loaded(m_loader->stats());
    }
    // Every note is known now: reminders may fire and missed ones be recorded (a half-built
    // index would make reminders look deleted). A vault with paused reminders never starts its
    // scheduler: an empty schedule() would cancel what the previous notebook armed.
    if (!m_remindersPaused)
        m_reminders->start();
    m_backups->start();
    // Every note is known: the extensions written in the notebook can be found and run.
    m_extensions->indexReady();
    // Every note is in the index now: its names and properties (while it was read, the narrow
    // revisions stood still; PageTools and All pages' folders follow the index meanwhile).
    bumpRevisions(true, true);
    setReady(false);
#ifdef Q_OS_WASM
    {
        const notebook::IndexLoader::Stats stats = indexStats();
        platform::reportIndexStats(int(stats.total - stats.attachments), int(stats.fromCache));
    }
    platform::reportIndexReady(); // for scripts/wasm-smoke.mjs and the browser benchmarks
#endif
}

void Workspace::stopIndexCache(const QString &why)
{
    if (m_indexCachePath.isEmpty())
        return;
    qCWarning(logging::lcIndex).noquote()
            << u"Index cache not saved (%1): none is written while this notebook is open"_s.arg(why);
    m_cacheKeeper.reset();
    m_indexCachePath.clear(); // indexingFinished() creates no new keeper
}

void Workspace::setReady(bool wasReady)
{
    if (wasReady != ready())
        Q_EMIT readyChanged();
    // The attachments' text is read once the notes are indexed (a few seconds later), and the
    // notes are embedded for search by meaning.
    if (ready()) {
        m_attachments->start();
        m_semantic->start();
    }
}

void Workspace::bumpRevisions(bool names, bool properties)
{
    // Both counters first: a handler of one signal reads the other already up to date.
    if (names)
        ++m_namesRevision;
    if (properties)
        ++m_propertiesRevision;
    if (names)
        Q_EMIT namesRevisionChanged();
    if (properties)
        Q_EMIT propertiesRevisionChanged();
}

qreal Workspace::indexProgress() const
{
    if (!m_vault || !indexing())
        return 1.0;
    return m_loader->progress();
}

void Workspace::onVaultChanged(const QList<VaultChange> &changes)
{
    QStringList changed;
    // The page properties of the changed notes before the change (propertiesRevision: compared
    // with them afterwards, O(changed notes); a note that is not there has none).
    QHash<QString, Properties> before;
    for (const VaultChange &c : changes) {
        for (const QString &path : {c.path, c.oldPath}) {
            if (path.isEmpty() || before.contains(path))
                continue;
            const ParsedNote *note = m_index->note(path);
            before.insert(path, note ? note->properties : Properties());
        }
    }
    m_extensions->notesChanging(changes); // (where they come from, the tasks before: hooks)
    if (WorkspaceAgents *agents = m_chats->agents()) // (an agent's shell command: its turn's, the text before)
        agents->notesChanging(changes);
    const int versionBefore = m_index->version();
    const quint64 reporting = m_vault->reportingWrite(); // (0: no async write of an editor)
    {
        VaultIndex::Batch batch(*m_index);
        for (const VaultChange &c : changes) {
            pdfFileChanged(c.path, c.oldPath);
            for (const QString &path : {c.path, c.oldPath}) { // (an old path for renames only)
                if (path.isEmpty())
                    continue;
                m_dataUrls.remove(path);
                m_dataUrlSizes.remove(path);
                if (m_loader)
                    m_loader->forget(path); // a worker's older read of it is dropped
            }
            switch (c.type) {
            case ChangeType::Created:
            case ChangeType::Modified:
                if (const auto it = m_preparedWrites.constFind(c.path);
                    reporting && it != m_preparedWrites.cend() && (*it)->ticket == reporting) {
                    // An editor's save, parsed on the writer: the note as written, no reading.
                    m_index->updatePrepared(std::move(*(*it)->note));
                    m_preparedWrites.erase(it);
                } else {
                    indexFile(c.path);
                }
                break;
            case ChangeType::Deleted:
                m_index->remove(c.path);
                m_vault->store()->remove(foldStateKey(c.path));
                break;
            case ChangeType::Renamed: {
                const QString content = VaultIndex::readsText(c.path) ? m_vault->readText(c.path) : QString();
                if (paths::isIgnored(c.path))
                    m_index->remove(c.oldPath);
                else
                    m_index->rename(c.oldPath, c.path, content);
                renamePathInLists(c.oldPath, c.path);
                break;
            }
            }
            if (c.type == ChangeType::Renamed && !paths::isIgnored(c.oldPath))
                changed.append(c.oldPath);
            if (!paths::isIgnored(c.path))
                changed.append(c.path);
        }
    }
    if (reporting) // (a note that did not come with its write's change: never kept)
        m_preparedWrites.removeIf([reporting](const auto &it) { return it.value()->ticket == reporting; });
    // Deletions and restores move files through the trash (.trash is not tracked itself).
    const bool listChanged =
            std::ranges::any_of(changes, [](const VaultChange &c) { return c.type != ChangeType::Modified; });
    bool propertiesChanged = false;
    for (auto it = before.cbegin(); it != before.cend() && !propertiesChanged; ++it) {
        const ParsedNote *note = m_index->note(it.key());
        propertiesChanged = (note ? note->properties : Properties()) != it.value();
    }
    // (An index that does not log that far back: any name may have changed.)
    const IndexChanges indexChanges = m_index->changesSince(versionBefore);
    const bool namesChanged = listChanged || !indexChanges.complete || indexChanges.names;
    ++m_revision;
    Q_EMIT revisionChanged();
    bumpRevisions(namesChanged, propertiesChanged);
    if (listChanged) {
        m_trashCount = -1;
        Q_EMIT trashChanged();
    }
    for (const VaultChange &c : changes) {
        if (c.type == ChangeType::Renamed)
            Q_EMIT pathRenamed(c.oldPath, c.path);
        else if (c.type == ChangeType::Deleted)
            Q_EMIT pathRemoved(c.path);
    }
    for (const QString &path : std::as_const(changed))
        Q_EMIT fileChanged(path);
    if (!changed.isEmpty()) {
        // An extension page loads again, "change" hooks run (docs/EXTENSIONS.md).
        m_extensions->notesChanged(changed);
        Q_EMIT filesChanged(changed);
        if (listChanged)
            Q_EMIT fileListChanged();
    }
}

// ---- EditorHost: files ----------------------------------------------------------------------

QString Workspace::read(const QString &path, bool *ok)
{
    if (!m_vault) {
        if (ok)
            *ok = false;
        return {};
    }
    // A document attachment (DOCX, PPTX, ODT, EPUB, XLSX, ODS, ODP) reads as its text: its read-only
    // page shows that, never the bytes of its archive.
    if (const auto format = attachments::documentFormatOf(path))
        return documentText(paths::normalize(path), *format, ok);
    return m_vault->readText(path, ok);
}

QString Workspace::documentText(const QString &path, attachments::DocumentFormat format, bool *ok)
{
    QFile file(m_vault->absolutePath(path));
    const bool exists = file.open(QIODevice::ReadOnly);
    if (ok)
        *ok = exists;
    if (!exists)
        return {};
    const std::optional<attachments::DocumentText> text = attachments::extractDocumentText(file, format);
    if (!text || text->status != attachments::DocumentText::Status::Ok)
        return tr("The text of this file cannot be read (protected, damaged or too large): open it in another app.");
    return text->pages.join(u"\n\n"_s);
}

bool Workspace::refusesPlaintext(const QString &path, const QString &content)
{
    // An encrypted page (docs/UI.md "Encrypted notes") holds Meld Encrypt's JSON only: what an editor
    // that does not decrypt it would write — the journal stream, a view, an extension — never goes
    // in (EncryptedPageHost writes the JSON).
    if (!markdown::isEncryptedNotePath(path) || content.isEmpty() || encryption::readNoteFile(content))
        return false;
    Q_EMIT errorOccurred(
            tr("“%1” is an encrypted page: it is changed only while it is unlocked.").arg(paths::basename(path)));
    return true;
}

bool Workspace::write(const QString &path, const QString &content)
{
    // fileChanged(path) follows, also for the editor that saved: the same page may be open in a
    // second pane (side panel) that has to reload. The saving editor recognises its own text
    // (PageController compares with what it wrote).
    if (!m_vault || refusesPlaintext(path, content))
        return false;
    // This device's own edit ("save" hooks). Over what text is not known here: an extension
    // page whose code this changes waits for approval.
    m_extensions->savedByEditor(path, content);
    const bool ok = m_vault->writeText(path, content, ChangeSource::User);
    if (!ok)
        Q_EMIT errorOccurred(tr("Could not save %1: %2").arg(path, m_vault->errorString()));
    return ok;
}

EditorHost::WriteResult Workspace::writeIfUnchanged(const QString &path, const QString &content,
                                                    const QString &expected)
{
    if (!m_vault || refusesPlaintext(path, content))
        return WriteResult::Failed;
    // This device's own edit ("save" hooks) of the text it expects there (an extension's trust).
    m_extensions->savedByEditor(path, content, expected);
    // A change found on disk is reported by the vault right away (onVaultChanged: fileChanged),
    // so the editor merges it before it saves again.
    switch (m_vault->writeTextIfUnchanged(path, content, expected, ChangeSource::User)) {
    case WriteOutcome::Written: return WriteResult::Written;
    case WriteOutcome::Changed: return WriteResult::Changed;
    case WriteOutcome::Failed: break;
    }
    Q_EMIT errorOccurred(tr("Could not save %1: %2").arg(path, m_vault->errorString()));
    return WriteResult::Failed;
}

void Workspace::writeIfUnchangedAsync(const QString &path, const QString &content, const QString &expected,
                                      WriteDone done)
{
    if (!m_vault || refusesPlaintext(path, content)) {
        done(WriteResult::Failed);
        return;
    }
    // This device's own edit ("save" hooks) of the text it expects there (an extension's trust),
    // before the write as for writeIfUnchanged().
    m_extensions->savedByEditor(path, content, expected);
    auto prepared = std::make_shared<PreparedWrite>();
    AsyncTextWrite write{.path = path, .content = content, .expected = expected, .source = ChangeSource::User};
    if (paths::isMarkdown(path) && !paths::isIgnored(path)) {
        // The parse runs on the writer, over the very text written (prepareSave() is pure), with
        // what the index compares with the note's indexed version.
        write.afterWrite = [prepared, path, config = m_vault->config()](const QString &text) {
            prepared->note = VaultIndex::prepareSave(path, text, config);
        };
    }
    write.done = [this, path, prepared, done = std::move(done)](WriteOutcome outcome) {
        if (outcome == WriteOutcome::Written && prepared->note && m_vault) {
            prepared->ticket = m_vault->reportingWrite();
            m_preparedWrites.insert(path, prepared);
        }
        switch (outcome) {
        case WriteOutcome::Written: done(WriteResult::Written); return;
        case WriteOutcome::Changed: done(WriteResult::Changed); return;
        case WriteOutcome::Failed: break;
        }
        // (A write the vault dropped because the notebook closed meanwhile: no message.)
        if (m_vault && m_vault->isOpen())
            Q_EMIT errorOccurred(tr("Could not save %1: %2").arg(path, m_vault->errorString()));
        done(WriteResult::Failed);
    };
    m_vault->writeTextIfUnchangedAsync(std::move(write));
}

void Workspace::waitForWrites()
{
    if (m_vault)
        m_vault->waitForWrites();
}

bool Workspace::holdsText(const QString &path, const QString &text) const
{
    return m_vault && m_vault->holdsText(path, text);
}

void Workspace::editorOpened(const QString &rawPath)
{
    // The pages editors show are watched themselves, so another program that rewrites one in
    // place is noticed at once (the vault's folder watches do not see that). Only those: reads
    // and saves of other pages (embeds, Tasks, Calendar, export) must not push them out of the
    // vault's bounded list of watched files.
    const QString path = paths::normalize(rawPath);
    if (path.isEmpty() || m_editorFiles[path]++ > 0)
        return;
    if (m_vault)
        m_vault->watchFile(path);
}

void Workspace::editorClosed(const QString &rawPath)
{
    const QString path = paths::normalize(rawPath);
    const auto it = m_editorFiles.find(path);
    if (it == m_editorFiles.end() || --it.value() > 0)
        return;
    m_editorFiles.erase(it);
    if (m_vault)
        m_vault->unwatchFile(path);
}

notebook::WorkerPool Workspace::workerPool()
{
    notebook::WorkerPool pool;
#ifdef BRULION_INDEX_THREADS
    if (!m_indexPool && indexWorkerCount() > 0)
        m_indexPool = new QThreadPool(this);
    pool = indexWorkerPool(static_cast<QThreadPool *>(m_indexPool));
#endif
    return pool;
}

QString Workspace::readFile(const QString &path)
{
    return read(path);
}

namespace {

/// The length of `bytes` without a UTF-8 sequence its end cuts short (a lead byte with fewer
/// continuation bytes after it than it announces); the whole length otherwise.
qsizetype utf8CompletePrefix(QByteArrayView bytes)
{
    const qsizetype n = bytes.size();
    // The last sequence starts at most 3 bytes before the end (4-byte sequences are the longest).
    for (qsizetype i = n - 1; i >= 0 && i >= n - 4; --i) {
        const auto b = static_cast<unsigned char>(bytes.at(i));
        if ((b & 0xC0) == 0x80)
            continue; // a continuation byte: its lead comes before it
        const qsizetype length = b >= 0xF0 ? 4 : b >= 0xE0 ? 3 : b >= 0xC0 ? 2 : 1;
        return i + length > n && b >= 0xC0 && b < 0xF8 ? i : n;
    }
    return n; // continuation bytes only: no character to complete
}

} // namespace

QVariantMap Workspace::readTextStart(const QString &path, int maxBytes) const
{
    QVariantMap out{{u"text"_s, QString()}, {u"truncated"_s, false}, {u"bytes"_s, 0}, {u"size"_s, 0}, {u"ok"_s, false}};
    if (!m_vault || path.isEmpty())
        return out;
    // Straight from the file: Vault::readText() reads it whole (a 20 MB photo: 20 MB of bytes and
    // 40 MB of text) for the 200 KB shown.
    QFile file(m_vault->absolutePath(path));
    if (!file.open(QIODevice::ReadOnly))
        return out;
    const qint64 size = file.size();
    QByteArray bytes = file.read(std::max(0, maxBytes));
    const bool truncated = bytes.size() < size;
    if (truncated)
        bytes.truncate(utf8CompletePrefix(bytes));
    QByteArrayView text(bytes);
    if (text.startsWith("\xEF\xBB\xBF"))
        text = text.sliced(3);
    const QLocale locale;
    out.insert(u"text"_s, QString::fromUtf8(text));
    out.insert(u"truncated"_s, truncated);
    out.insert(u"bytes"_s, double(bytes.size()));
    out.insert(u"size"_s, double(size));
    out.insert(u"bytesText"_s, locale.formattedDataSize(bytes.size(), 1, QLocale::DataSizeTraditionalFormat));
    out.insert(u"sizeText"_s, locale.formattedDataSize(size, 1, QLocale::DataSizeTraditionalFormat));
    out.insert(u"ok"_s, true);
    return out;
}

bool Workspace::writeFile(const QString &path, const QString &content)
{
    return write(path, content);
}

bool Workspace::exists(const QString &path) const
{
    return m_vault && m_vault->exists(path);
}

bool Workspace::tasksIgnored(const QString &path) const
{
    const ParsedNote *note = m_index ? m_index->note(paths::normalize(path)) : nullptr;
    return note && markdown::tasksIgnored(*note);
}

QString Workspace::pageTitle(const QString &path) const
{
    return paths::pageTitle(path);
}

QString Workspace::folderOf(const QString &path) const
{
    return paths::dirname(path);
}

bool Workspace::isPicture(const QString &path) const
{
    return paths::isPicturePath(path);
}

bool Workspace::isMedia(const QString &path) const
{
    return paths::isMediaPath(path);
}

bool Workspace::isVideo(const QString &path) const
{
    return paths::isVideoPath(path);
}

bool Workspace::canDecodePicture(const QString &path) const
{
    return paths::isPicturePath(path) && editor::canDecodePictureFormat(path);
}

bool Workspace::isDrawing(const QString &rawPath) const
{
    if (!m_vault || rawPath.isEmpty())
        return false;
    // The vault's own file (also in the browser: IDBFS is a folder of files there too).
    const QString path = paths::normalize(rawPath);
    const bool markdown = path.endsWith(u".md"_s, Qt::CaseInsensitive);
    if (!markdown && !path.endsWith(u".svg"_s, Qt::CaseInsensitive)
        && !path.endsWith(u".excalidraw"_s, Qt::CaseInsensitive))
        return false;
    if (markdown && m_index) {
        // An Obsidian Excalidraw plugin file: the note's frontmatter has the plugin's key — the
        // index knows without reading the file (bindings ask this for every page opened).
        if (const ParsedNote *note = m_index->note(path))
            return note->frontmatter.contains(drawing::ExcalidrawPluginKey.toString());
    }
    return m_vault->exists(path) && editor::localFileIsDrawing(m_vault->absolutePath(path));
}

QSize Workspace::drawingSize(const QString &path) const
{
    if (!m_vault || path.isEmpty() || !m_vault->reaches(path))
        return {};
    return editor::localDrawingSize(m_vault->absolutePath(paths::normalize(path)));
}

QByteArray Workspace::readAttachment(const QString &path) const
{
    if (!m_vault || path.isEmpty())
        return {};
    bool ok = false;
    const QByteArray bytes = m_vault->readBinary(paths::normalize(path), &ok);
    return ok ? bytes : QByteArray();
}

bool Workspace::writeAttachment(const QString &rawPath, const QByteArray &data)
{
    if (!m_vault || rawPath.isEmpty() || data.isEmpty())
        return false;
    const QString path = paths::normalize(rawPath);
    // Only over the file as it is on disk: one deleted there (another device through Syncthing, a
    // file manager) whose deletion the vault has not seen yet is never written again. The read
    // that fails makes the vault check the path, so pathRemoved follows.
    if (!QFileInfo(m_vault->absolutePath(path)).isFile()) {
        m_vault->readBinary(path);
        return false;
    }
    releasePdfReaders(path);
    if (m_vault->writeBinary(path, data, ChangeSource::User))
        return true;
    Q_EMIT errorOccurred(tr("Could not save the drawing %1: %2").arg(paths::basename(path), m_vault->errorString()));
    return false;
}

QString Workspace::createAttachment(const QString &rawPath, const QByteArray &data)
{
    if (!m_vault || rawPath.isEmpty() || data.isEmpty())
        return {};
    const QString path = paths::normalize(rawPath);
    const VaultPath created = m_vault->createBinary(path, data, ChangeSource::User);
    if (created.isEmpty())
        Q_EMIT errorOccurred(
                tr("Could not save the drawing %1: %2").arg(paths::basename(path), m_vault->errorString()));
    return created;
}

QString Workspace::createCanvas(const QString &folder)
{
    if (!m_vault)
        return {};
    const QString base = paths::normalize(folder.isEmpty() ? m_vault->config().newPagesFolder : folder);
    const QString wanted = paths::join(base, paths::sanitizeFileName(tr("Untitled canvas")) + u".canvas"_s);
    const QString path = paths::uniquePath(wanted, [this](const VaultPath &p) { return m_vault->exists(p); });
    const VaultPath created = m_vault->createBinary(path, canvas::emptyCanvasText().toUtf8(), ChangeSource::User);
    if (created.isEmpty())
        Q_EMIT errorOccurred(
                tr("Could not create the canvas %1: %2").arg(paths::basename(path), m_vault->errorString()));
    return created;
}

QString Workspace::createUntitledPage(const QString &folder, const QString &mode)
{
    if (!m_vault)
        return {};
    const QString base = paths::normalize(folder.isEmpty() ? m_vault->config().newPagesFolder : folder);
    const QString wanted = paths::join(base, paths::sanitizeFileName(tr("Untitled")) + u".md"_s);
    const QString path = paths::uniquePath(wanted, [this](const VaultPath &p) { return m_vault->exists(p); });
    return createPage(paths::pageTitle(path), base, mode);
}

QString Workspace::journalDate(const QString &path) const
{
    if (!m_vault)
        return {};
    const auto date = markdown::journalDateFromPath(path, m_vault->config());
    return date ? date->toString(Qt::ISODate) : QString();
}

// ---- EditorHost: index-backed helpers --------------------------------------------------------

QVariantList Workspace::suggestPages(const QString &prefix, int limit) const
{
    QVariantList out;
    if (!m_index)
        return out;
    for (const PageSuggestion &s : m_index->suggestPages(prefix, limit)) {
        QVariantMap m{{u"path"_s, s.path}, {u"title"_s, s.title}, {u"folder"_s, paths::dirname(s.path)}};
        if (!s.alias.isEmpty())
            m.insert(u"alias"_s, s.alias);
        out.append(m);
    }
    return out;
}

QVariantList Workspace::suggestBlocks(const QString &text, int limit) const
{
    QVariantList out;
    if (!m_index)
        return out;
    for (const BlockRef &ref : m_index->suggestBlocks(text, limit)) {
        const ParsedNote *note = m_index->note(ref.path);
        const Block *block = blockAt(note, ref.blockIndex);
        if (!block)
            continue;
        QVariantMap m{{u"path"_s, ref.path},
                      {u"line"_s, block->line},
                      {u"text"_s, lineOf(block->text)},
                      {u"title"_s, note->title}};
        if (!block->id.isEmpty())
            m.insert(u"blockId"_s, block->id);
        out.append(m);
    }
    return out;
}

markdown::MacroView Workspace::macroView(const markdown::MacroSpan &macro, const QString &path) const
{
    return m_extensions->macroView(macro, path);
}

void Workspace::followExtensionStyles()
{
    QList<editor::InputRule> rules;
    for (const extensions::InputRule &r : m_extensions->inputRules())
        rules.append({r.match, r.replace, r.word});
    m_inputRules = rules;
    QHash<QString, editor::BlockTagStyle> styles;
    for (const extensions::TagStyle &t : m_extensions->tagStyles()) // a later one wins its tag
        styles.insert(extensions::tagStyleKey(t.tag), editor::BlockTagStyle{t.tint, t.fill, t.bar});
    if (styles != m_tagStyles) {
        m_tagStyles = styles;
        Q_EMIT tagStylesChanged();
    }
}

QVariantList Workspace::suggestMacros(const QString &prefix, int limit) const
{
    return m_extensions->macroSuggestions(prefix, limit);
}

QVariantList Workspace::embeddableViews() const
{
    return m_extensions->embeddableViews();
}

std::optional<QString> Workspace::templateVariable(const QString &extension, const QString &name,
                                                   const QString &arguments, const QVariantMap &context)
{
    return m_extensions->templateVariable(extension, name, arguments, context);
}

QVariantList Workspace::suggestTags(const QString &prefix, int limit) const
{
    QVariantList out;
    if (!m_index || limit <= 0)
        return out;
    // VaultIndex::suggestTags(): tags in use, then pages no tag names yet, then tags containing
    // the text (a tag names a page, docs/SYNTAX.md §3).
    for (const TagSuggestion &s : m_index->suggestTags(prefix, limit)) {
        QVariantMap m{{u"tag"_s, s.tag}, {u"count"_s, s.count}, {u"kind"_s, s.page ? u"page"_s : u"tag"_s}};
        if (!s.path.isEmpty()) {
            m.insert(u"path"_s, s.path);
            m.insert(u"title"_s, paths::pageTitle(s.path));
            m.insert(u"folder"_s, paths::dirname(s.path));
        }
        out.append(m);
    }
    return out;
}

QVariantList Workspace::propertyKeys() const
{
    QVariantList out;
    if (!m_index)
        return out;
    const QList<PropertyKeyInfo> keys = m_index->propertyKeys(); // (shared with the index's cache)
    for (const PropertyKeyInfo &k : keys)
        out.append(QVariantMap{{u"key"_s, k.key}, {u"count"_s, k.count}, {u"type"_s, k.type}});
    return out;
}

QVariantList Workspace::propertyValues(const QString &key, const QString &prefix, int limit) const
{
    QVariantList out;
    if (!m_index)
        return out;
    for (const PropertyValueCount &v : m_index->propertyValues(key, prefix, limit))
        out.append(QVariantMap{{u"value"_s, v.value}, {u"count"_s, v.count}});
    return out;
}

QString Workspace::resolveLink(const QString &target, const QString &fromPath) const
{
    if (!m_index)
        return {};
    return m_index->resolveLink(target, fromPath).value_or(QString());
}

markdown::PageIcon Workspace::pageIcon(const QString &path) const
{
    const ParsedNote *note = m_index && !path.isEmpty() ? m_index->note(path) : nullptr;
    return note ? editor::availablePageIcon(markdown::pageLook(note->properties).icon) : markdown::PageIcon();
}

QVariantList Workspace::pictureAttachments(const QString &query, int limit) const
{
    QVariantList out;
    if (!m_index || limit <= 0)
        return out;
    const QStringList words = text::foldKey(query).split(u' ', Qt::SkipEmptyParts);
    const QList<VaultPath> attachments = m_index->attachments(); // (shared with the index's cache)
    for (const VaultPath &path : attachments) {
        if (out.size() >= limit)
            break;
        if (paths::isIgnored(path) || !paths::isPicturePath(path) || !editor::canDecodePictureFormat(path))
            continue;
        const QString key = text::foldKey(path);
        if (!std::ranges::all_of(words, [&](const QString &w) { return key.contains(w); }))
            continue;
        const qsizetype slash = path.lastIndexOf(u'/');
        out.append(QVariantMap{{u"path"_s, path},
                               {u"title"_s, path.mid(slash + 1)},
                               {u"folder"_s, slash < 0 ? QString() : path.left(slash)},
                               {u"url"_s, assetUrl(path)}});
    }
    return out;
}

QVariantMap Workspace::pageIconOf(const QString &path) const
{
    return editor::pageIconMap(pageIcon(paths::normalize(path)));
}

QVariantMap Workspace::linkPart(const QString &target, int part, const QString &fromPath) const
{
    return linkPartToMap(m_index ? m_index->resolveLinkPart(target, part, fromPath) : std::nullopt);
}

QString Workspace::blockText(const QString &blockId) const
{
    const auto ref = m_index ? m_index->blockById(blockId) : std::nullopt;
    const Block *block = ref ? blockAt(m_index->note(ref->path), ref->blockIndex) : nullptr;
    return block ? block->text : QString();
}

bool Workspace::blockIdTaken(const QString &blockId) const
{
    return m_index && !blockId.isEmpty() && m_index->blockById(blockId).has_value();
}

QString Workspace::linkedBlockText(const QString &path, const QString &blockId) const
{
    const ParsedNote *note = m_index ? m_index->note(path) : nullptr;
    if (!note)
        return {};
    if (const Block *block = blockAt(note, note->blockIds.value(blockId, -1)))
        return block->text;
    return blockText(blockId); // moved to another page (resolveRoute follows it there)
}

QString Workspace::ensureBlockId(const QString &path, int line)
{
    if (!m_vault)
        return {};
    bool ok = false;
    const QString content = m_vault->readText(path, &ok);
    if (!ok)
        return {};
    finishIndexing(); // a new id avoids every id of the vault, also those not indexed yet
    const auto taken = [this](const QString &id) { return blockIdTaken(id); };
    const markdown::EnsuredBlockId result = markdown::ensureBlockId(content, line, taken);
    if (result.id.isEmpty())
        return {};
    // Written as an ordinary change: an editor showing that page reloads it (fileChanged).
    if (result.content != content) {
        if (isNotUtf8(*m_vault, path, content)) {
            qCWarning(lcWorkspace) << "Not adding a block id to" << path << "- it is not UTF-8 text";
            return {};
        }
        if (!m_vault->writeText(path, result.content, ChangeSource::User))
            return {};
    }
    return result.id;
}

QVariantList Workspace::templates() const
{
    QVariantList out;
    if (!m_vault)
        return out;
    const QString folder = paths::normalize(m_vault->config().templatesFolder);
    if (folder.isEmpty())
        return out;
    const QString prefix = folder + u'/';
    QStringList found;
    const QList<FileStat> files = m_vault->markdownFiles();
    for (const FileStat &f : files) {
        if (f.path.startsWith(prefix, Qt::CaseInsensitive))
            found.append(f.path);
    }
    // By title as people read them, not by code units ("journal" before "Spotkanie").
    std::ranges::sort(found, [](const QString &a, const QString &b) {
        return QString::compare(paths::pageTitle(a), paths::pageTitle(b), Qt::CaseInsensitive) < 0;
    });
    for (const QString &path : std::as_const(found))
        out.append(pageEntry(path));
    return out;
}

// ---- EditorHost: assets ----------------------------------------------------------------------

QUrl Workspace::assetUrl(const QString &path) const
{
    if (!m_vault || path.isEmpty())
        return {};
    const QString key = paths::normalize(path);
    // A picture by its file: URL is read by Qt, not by the vault — never what the vault does not
    // reach (a link to a file, a linked folder it does not follow).
    if (!m_vault->reaches(key))
        return {};
    if (!m_dataUrlAssets) {
        QUrl url = QUrl::fromLocalFile(m_vault->absolutePath(key));
        // A drawing changes under the same name (the drawing editor's saves): its version in the
        // URL, as Qt's pixmap cache keys by the URL — the embeds and the picture view load the
        // new one, the file is still found (a local file's query is not part of its path).
        if (key.endsWith(u".svg"_s, Qt::CaseInsensitive) && isDrawing(key)) {
            if (const std::optional<FileStat> st = m_vault->stat(key))
                url.setQuery(u"v="_s + statVersion(*st));
        }
        return url;
    }
    if (const auto cached = m_dataUrls.constFind(key); cached != m_dataUrls.constEnd())
        return cached.value();
    bool ok = false;
    const QByteArray bytes = m_vault->readBinary(key, &ok);
    if (!ok)
        return {};
    const QString mime = QMimeDatabase().mimeTypeForFile(key, QMimeDatabase::MatchExtension).name();
    QUrl url(u"data:"_s + mime + u";base64,"_s + QString::fromLatin1(bytes.toBase64()));
    m_dataUrls.insert(key, url);
    if (mime.startsWith(u"image/"_s)) {
        QBuffer buffer;
        buffer.setData(bytes);
        if (buffer.open(QIODevice::ReadOnly))
            m_dataUrlSizes.insert(key, editor::pictureSize(&buffer, key));
    }
    return url;
}

QUrl Workspace::drawingUrl(const QString &path, bool dark) const
{
    if (!m_vault || path.isEmpty() || !m_vault->reaches(path))
        return {};
    // The vault's own file (in the browser too: IDBFS is a folder of files there), read by the
    // image provider "drawing" (src/app/drawing/drawingimageprovider.h, the URL's format there);
    // the version keeps Qt's pixmap cache honest, as in assetUrl().
    const QString key = paths::normalize(path);
    const std::optional<FileStat> st = m_vault->stat(key);
    const QString version = st ? statVersion(*st) : QString();
    // An Obsidian Excalidraw plugin drawing: the pictures of its "## Embedded Files", their links
    // resolved here (the provider runs in another thread), read once per version of the file.
    QString pictures;
    if (paths::isMarkdown(key)) {
        QList<drawing::EmbeddedFile> files;
        if (const auto cached = m_drawingPictures.constFind(key);
            cached != m_drawingPictures.constEnd() && cached->first == version) {
            files = cached->second;
        } else {
            const QByteArray bytes = readAttachment(key);
            if (drawing::looksLikeExcalidrawMarkdown(bytes.left(drawing::HeadBytes)))
                files = drawing::embeddedFiles(bytes);
            m_drawingPictures.insert(key, {version, files});
        }
        // (Resolved on every call: a picture that arrives later shows.)
        for (const drawing::EmbeddedFile &f : std::as_const(files)) {
            const QString picture = attachmentPathOf(f.link, key);
            const std::optional<FileStat> pictureStat = picture.isEmpty() ? std::nullopt : m_vault->stat(picture);
            if (!pictureStat)
                continue;
            const QString absolute = QDir::fromNativeSeparators(m_vault->absolutePath(picture));
            pictures += u"&f="_s + percentEncoded(f.fileId + u':' + absolute) + u"&fv="_s + statVersion(*pictureStat);
        }
    }
    const QString drawingFile = percentEncoded(QDir::fromNativeSeparators(m_vault->absolutePath(key)));
    return QUrl(u"image://drawing/"_s + drawingFile + u"?v="_s + percentEncoded(version) + u"&dark="_s
                        + (dark ? u'1' : u'0') + pictures,
                QUrl::StrictMode);
}

QSize Workspace::assetPixelSize(const QString &path) const
{
    if (!m_dataUrlAssets || !m_vault || path.isEmpty())
        return {};
    const QString key = paths::normalize(path);
    if (!m_dataUrls.contains(key))
        assetUrl(path);
    return m_dataUrlSizes.value(key);
}

QSize Workspace::pictureSize(const QString &path) const
{
    if (!m_vault || path.isEmpty())
        return {};
    // A `.excalidraw` scene or an Obsidian Excalidraw plugin file: its preview's size (the drawing
    // image provider draws it so; an SVG drawing has its root's size, as any picture).
    if ((path.endsWith(u".md"_s, Qt::CaseInsensitive) || path.endsWith(u".excalidraw"_s, Qt::CaseInsensitive))
        && isDrawing(path))
        return drawingSize(path);
    const QSize pixels = assetPixelSize(path); // WebAssembly: the data URL's bytes (cached above)
    if (pixels.isValid() && !pixels.isEmpty())
        return pixels;
    const QUrl url = assetUrl(path); // desktop / Android: the file on disk
    return url.isLocalFile() ? editor::localPictureSize(url.toLocalFile()) : QSize();
}

QString Workspace::saveAttachment(const QString &fileName, const QByteArray &data)
{
    if (!m_vault)
        return {};
    QString name = pickedFileName(fileName);
    if (name.isEmpty())
        name = u"attachment-"_s + now().toString(u"yyyyMMdd-HHmmss"_s);
    // sanitizeFileName keeps the extension (dots are allowed) and drops separators/reserved chars.
    name = paths::sanitizeFileName(name);
    if (paths::extension(name).isEmpty()) {
        // Pasted images often come without a name: take the type from the bytes, so the embed
        // shows the image and other programs recognise the file. Plain text stays as it is.
        const QMimeType type = QMimeDatabase().mimeTypeForData(data);
        const QString suffix = type.preferredSuffix();
        if (!suffix.isEmpty() && !type.inherits(u"text/plain"_s) && !type.isDefault())
            name += u'.' + suffix;
    }
    const QString folder = paths::normalize(m_vault->config().attachmentsFolder);
    const VaultPath path = m_vault->createBinary(paths::join(folder, name), data, ChangeSource::User);
    if (path.isEmpty())
        Q_EMIT errorOccurred(tr("Could not save the attachment %1: %2").arg(name, m_vault->errorString()));
    return path;
}

QString Workspace::importAttachment(const QString &fileName, const QByteArray &data)
{
    if (!m_vault || data.isEmpty())
        return {};
    // The same file picked again (another slide of the lecture's PDF): the one already stored —
    // under its name or one saveAttachment() gave it ("Slajdy 2.pdf").
    // (sanitizeFileName() names a nameless file "Untitled".)
    const VaultPath path = paths::join(paths::normalize(m_vault->config().attachmentsFolder),
                                       paths::sanitizeFileName(pickedFileName(fileName)));
    const QString ext = paths::extension(path);
    const QString stem = path.left(path.size() - ext.size());
    for (int i = 1; i <= 50; ++i) {
        const VaultPath candidate = m_vault->existingCase(i == 1 ? path : stem + u' ' + QString::number(i) + ext);
        const std::optional<FileStat> stat = m_vault->stat(candidate);
        if (!stat)
            break;
        bool ok = false;
        if (!stat->isDir && stat->size == data.size() && m_vault->readBinary(candidate, &ok) == data && ok) {
            // Used again: no longer the abandoned pick's own copy (discardImport() keeps it).
            m_importedCopies.remove(candidate);
            return candidate;
        }
    }
    const QString stored = saveAttachment(fileName, data);
    if (!stored.isEmpty())
        m_importedCopies.insert(stored);
    return stored;
}

QString Workspace::importAttachment(const QUrl &file, qint64 maxBytes)
{
    if (!m_vault)
        return {};
    const QString root = QFileInfo(m_vault->rootPath()).canonicalFilePath();
    // The picked file on disk: a local one, or the file an Android document's URI names (the
    // system's picker gives content:// URIs also for the notebook's own files).
    QString local;
    if (file.isLocalFile())
        local = file.toLocalFile();
    else if (file.scheme() == u"content")
        local = platform::localPathOfDocument(file, platform::primaryStorageOf(root));
    if (!local.isEmpty() && !root.isEmpty()) {
        // A file of the notebook itself (the lecture's PDF synced into it): used where it is.
        const QString absolute = QFileInfo(local).canonicalFilePath();
        if (!absolute.isEmpty()) {
            const QString relative = QDir(root).relativeFilePath(absolute);
            if (!relative.startsWith(u"../"_s) && relative != u".."_s && !QDir::isAbsolutePath(relative)
                && QFileInfo(absolute).isFile()) {
                const QString path = m_vault->existingCase(paths::normalize(relative));
                m_importedCopies.remove(path);
                return path;
            }
        }
    }
    return EditorHost::importAttachment(file, maxBytes);
}

void Workspace::discardImport(const QString &path)
{
    if (!m_vault || !m_importedCopies.remove(path))
        return;
    releasePdfReaders(path);
    if (!m_vault->removePermanently(path, ChangeSource::User))
        qCWarning(lcWorkspace).noquote() << "could not remove the abandoned attachment" << path
                                         << m_vault->errorString();
}

QString Workspace::absoluteFilePath(const QString &path) const
{
    // (The PDF viewer and drawings' backdrops read the file itself: never one the vault does not reach.)
    if (!m_vault || path.isEmpty() || !m_vault->reaches(path))
        return {};
    return m_vault->absolutePath(paths::normalize(path));
}

// ---- EditorHost: context and navigation ------------------------------------------------------

QVariantMap Workspace::vaultConfig() const
{
    // The command line's JSON of the settings (notebook::vaultConfigJson): one serializer for both.
    return notebook::vaultConfigJson(m_vault ? m_vault->config() : VaultConfig()).toVariantMap();
}

bool Workspace::setConfig(const QVariantMap &map)
{
    if (!m_vault)
        return false;
    VaultConfig c = m_vault->config();
    const auto folder = [&](const char *key, QString &field) {
        if (const auto it = map.constFind(QString::fromLatin1(key)); it != map.constEnd())
            field = paths::normalize(it->toString());
    };
    folder("journalsFolder", c.journalsFolder);
    folder("newPagesFolder", c.newPagesFolder);
    folder("attachmentsFolder", c.attachmentsFolder);
    folder("templatesFolder", c.templatesFolder);
    folder("journalTemplate", c.journalTemplate);
    folder("weeklyFolder", c.weeklyFolder);
    folder("weeklyTemplate", c.weeklyTemplate);
    folder("monthlyFolder", c.monthlyFolder);
    folder("monthlyTemplate", c.monthlyTemplate);
    for (const auto &[key, period, field] :
         {std::tuple{u"weeklyFileFormat"_s, periodic::Period::Week, &c.weeklyFileFormat},
          std::tuple{u"monthlyFileFormat"_s, periodic::Period::Month, &c.monthlyFileFormat}}) {
        if (!map.contains(key))
            continue;
        const QString format = map.value(key).toString().trimmed();
        if (!periodic::isUsableFormat(period, format))
            return false;
        *field = format;
    }
    if (map.contains(u"journalFileFormat"_s)) {
        const QString format = map.value(u"journalFileFormat"_s).toString().trimmed();
        if (!isUsableJournalFormat(format))
            return false;
        c.journalFileFormat = format;
    }
    if (map.contains(u"defaultReminderTime"_s)) {
        const QTime t = QTime::fromString(map.value(u"defaultReminderTime"_s).toString().trimmed(), u"H:mm"_s);
        if (!t.isValid())
            return false;
        c.defaultReminderTime = t;
    }
    if (map.contains(u"weekStartsOn"_s)) {
        const int day = map.value(u"weekStartsOn"_s).toInt();
        if (day < 1 || day > 7)
            return false;
        c.weekStartsOn = Qt::DayOfWeek(day);
    }
    // Note modes: "outline" | "document" (anything else is refused).
    for (const auto &[key, field] :
         {std::pair{u"journalMode"_s, &c.journalMode}, std::pair{u"pageMode"_s, &c.pageMode}}) {
        if (!map.contains(key))
            continue;
        const auto mode = markdown::parseNoteMode(map.value(key).toString());
        if (!mode)
            return false;
        *field = *mode;
    }
    // The flashcards' settings (the plugin's): a map of the keys to change.
    if (map.contains(u"flashcards"_s) && !applyFlashcardsConfig(c.flashcards, map.value(u"flashcards"_s).toMap()))
        return false;
    // The notebook's theme page: a Markdown file's path in the notebook, "" none (ThemePages).
    if (map.contains(u"themePage"_s)) {
        const QString theme = paths::normalize(map.value(u"themePage"_s).toString());
        if (!theme.isEmpty() && (!paths::isMarkdown(theme) || paths::isIgnored(theme)))
            return false;
        c.themePage = theme;
    }
    if (sameVaultConfig(c, m_vault->config()))
        return true;
    if (!m_vault->saveConfig(c)) {
        Q_EMIT errorOccurred(tr("Could not save the notebook settings: %1").arg(m_vault->errorString()));
        return false;
    }
    return true;
}

QStringList Workspace::configWarnings() const
{
    return m_vault ? m_vault->configWarnings() : QStringList();
}

QStringList Workspace::configFromObsidian() const
{
    return m_vault ? m_vault->configAdoptedFromObsidian() : QStringList();
}

QString Workspace::settingsNote() const
{
    return m_vault ? m_vault->settingsNote() : QString();
}

bool Workspace::undoMark(const QString &path, const QString &mark, bool on)
{
    if (mark == u"pinned")
        return m_chats->setPinned(path, !on);
    if (mark == u"archived")
        return m_chats->setArchived(path, !on);
    if (mark == u"settled")
        return on ? m_codeThreads->unsettle(path) : m_codeThreads->settle(path);
    return mark == u"snoozed" && m_codeThreads->wake(path);
}

QString Workspace::notebookLayout() const
{
    return m_vault ? uilayout::blockOf(m_vault->settingsNoteText()) : QString();
}

QString Workspace::moveSettingsToNote()
{
    if (!m_vault)
        return {};
    // (An ordinary page of that name is never taken over: the other name, else none.)
    QString path = m_vault->settingsNote();
    QStringList names = settingsnote::noteNames();
    names.move(names.indexOf(settingsnote::noteName(m_language)), 0);
    for (int i = 0; path.isEmpty() && i < names.size(); ++i)
        if (!exists(names.at(i)))
            path = names.at(i);
    if (path.isEmpty()) {
        Q_EMIT errorOccurred(tr("Pages named “%1” are there already: rename one to move the settings into a note.")
                                     .arg(names.join(u"”, “"_s)));
        return {};
    }
    const QString before = exists(path) ? read(path) : QString();
    const QString note = settingsnote::migratedNote(m_vault->configJson(), before, m_language);
    if (note != before && !write(path, note)) {
        Q_EMIT errorOccurred(tr("Could not save the notebook settings: %1").arg(m_vault->errorString()));
        return {};
    }
    return path;
}

bool Workspace::saveAdoptedConfig()
{
    if (!m_vault)
        return false;
    if (!m_vault->saveConfig(m_vault->config())) {
        Q_EMIT errorOccurred(tr("Could not save the notebook settings: %1").arg(m_vault->errorString()));
        return false;
    }
    return true;
}

void Workspace::navigate(const QVariantMap &route, bool newPane)
{
    Q_EMIT navigationRequested(resolveRoute(route), newPane);
}

QVariantMap Workspace::resolveRoute(const QVariantMap &route)
{
    // A tag names a page (docs/SYNTAX.md §3): a click on #tag opens that page, created by its
    // first content when it does not exist yet. {view: "tag", overview: true} (and routes the
    // shell navigates to itself) keep the tag overview. `fromTag`: a page not written yet waits for
    // a tap on touch screens instead of bringing the keyboard over the blocks with the tag.
    const QString view = route.value(u"view"_s).toString();
    if (view == u"tag" && !route.value(u"overview"_s).toBool() && m_vault) {
        const QString tag = route.value(u"tag"_s).toString();
        const QString path = tagPage(tag);
        if (!path.isEmpty())
            return {{u"view"_s, u"page"_s}, {u"path"_s, path}, {u"fromTag"_s, tag}};
        return route;
    }
    if (view != u"page" || !m_vault)
        return route;
    const QString blockId = route.value(u"blockId"_s).toString();
    // [[Page#^id]] whose block was moved to another page (cut and pasted, a block moved by hand):
    // the index knows where the id is now. Only when the linked page is known and lacks the id.
    if (const QString path = route.value(u"path"_s).toString(); !path.isEmpty()) {
        if (blockId.isEmpty() || !m_index)
            return route;
        finishIndexing();
        const ParsedNote *note = m_index->note(path);
        if (!note || note->blockIds.contains(blockId))
            return route;
        if (const auto ref = m_index->blockById(blockId); ref && ref->path != path) {
            QVariantMap moved = route;
            moved.insert(u"path"_s, ref->path);
            moved.remove(u"target"_s);
            return moved;
        }
        return route;
    }
    // Page routes the editor could not resolve itself: {view: "page", blockId} for a ((block)) of
    // another page, {view: "page", target} for a link to a page that does not exist. Right after
    // opening the index is still being built: what looks unresolved may exist.
    finishIndexing();
    // A path part of a link ([[Firma/Adam]]: "Firma"): the page, the folder's pages or a new page
    // (VaultIndex::resolveLinkPart() — what its colour said).
    if (route.contains(u"linkPart"_s)) {
        const auto part = m_index ? m_index->resolveLinkPart(route.value(u"linkTarget"_s).toString(),
                                                             route.value(u"linkPart"_s).toInt(),
                                                             route.value(u"from"_s).toString())
                                  : std::nullopt;
        if (!part)
            return {};
        switch (part->kind) {
        case markdown::LinkPartTarget::Kind::Page: return {{u"view"_s, u"page"_s}, {u"path"_s, part->path}};
        case markdown::LinkPartTarget::Kind::Folder: return {{u"view"_s, u"allPages"_s}, {u"path"_s, part->path}};
        case markdown::LinkPartTarget::Kind::New: {
            const QString path = newPagePath(part->prefix);
            if (path.isEmpty())
                return {};
            return {{u"view"_s, u"page"_s}, {u"path"_s, path}, {u"target"_s, part->prefix}};
        }
        }
        return {};
    }
    QVariantMap out = route;
    if (!blockId.isEmpty() && m_index) {
        if (const auto ref = m_index->blockById(blockId)) {
            out.insert(u"path"_s, ref->path);
            return out;
        }
    }
    const QString target = route.value(u"target"_s).toString().trimmed();
    if (target.isEmpty())
        return out;
    QString path = resolveLink(target, QString());
    if (path.isEmpty())
        path = newPagePath(target);
    if (!path.isEmpty())
        out.insert(u"path"_s, path);
    return out;
}

QString Workspace::tagPage(const QString &rawTag)
{
    if (!m_vault)
        return {};
    QString tag = rawTag.trimmed();
    if (tag.startsWith(u'#'))
        tag.remove(0, 1);
    if (tag.startsWith(u"[["_s) && tag.endsWith(u"]]"_s) && tag.size() >= 4)
        tag = tag.mid(2, tag.size() - 4).trimmed();
    while (tag.endsWith(u'/'))
        tag.chop(1);
    if (tag.trimmed().isEmpty())
        return {};
    // Right after opening the index is still being built: what looks unresolved may exist.
    finishIndexing();
    if (m_index) {
        if (const auto page = m_index->resolveTag(tag))
            return *page;
        // A new page is named as the tag was first written (#Praca and #praca: "Praca.md"),
        // whichever spelling was clicked.
        const QString key = unicode::nfc(tag).toLower();
        const QList<TagCount> tags = m_index->tags();
        if (const auto t = std::ranges::find(tags, key, &TagCount::tag); t != tags.end() && !t->display.isEmpty())
            tag = t->display;
    }
    return newPagePath(tag);
}

QString Workspace::newPagePath(const QString &target) const
{
    return m_vault ? notebook::newPagePath(*m_vault, target) : QString();
}

void Workspace::openUrl(const QUrl &url)
{
    // brulion:// links (docs/UI.md "Automation") go to the app's own checks.
    if (const QString scheme = url.scheme().toLower(); scheme == u"brulion" || scheme == u"web+brulion") {
        Q_EMIT automationUriRequested(url.toString(QUrl::FullyEncoded));
        return;
    }
    // Only links meant for the browser / mail client; never file:, javascript: or app schemes
    // from note content.
    static const QStringList allowed{u"http"_s, u"https"_s, u"mailto"_s};
    if (!url.isValid() || !allowed.contains(url.scheme().toLower())) {
        qCWarning(lcWorkspace) << "Refusing to open" << url.scheme() << "link";
        return;
    }
    platform::openUrl(url);
}

// ---- Pages ------------------------------------------------------------------------------------

QString Workspace::createPage(const QString &title, const QString &folder, const QString &mode)
{
    if (!m_vault)
        return {};
    const notebook::CreatedPage page =
            notebook::createPage(*m_vault, title, folder, markdown::parseNoteMode(mode), QString(), ChangeSource::User);
    // A page whose name differs only in letter case ("dom" next to "Dom"): one file on Android's
    // shared storage and other case-insensitive folders a synced vault may land in, and one page
    // for links — that page is opened instead of a second one.
    if (page.existing)
        Q_EMIT noticeOccurred(tr("“%1” is the page “%2” (names that differ only in letter case are the same page).")
                                      .arg(paths::pageTitle(page.wanted), paths::pageTitle(page.path)));
    else if (page.problem.kind == notebook::PathProblem::Failed)
        Q_EMIT errorOccurred(tr("Could not create the page: %1").arg(page.problem.detail));
    return page.path;
}

QString Workspace::deletePage(const QString &rawPath)
{
    if (!m_vault)
        return {};
    const QString path = paths::normalize(rawPath);
    if (path.isEmpty() || !m_vault->exists(path))
        return {};
    releasePdfReaders(path);
    const notebook::DeletedPath deleted = notebook::deletePath(*m_vault, path, ChangeSource::User);
    if (deleted.trashPath.isEmpty()) {
        Q_EMIT errorOccurred(
                tr("Could not move “%1” to the trash: %2").arg(paths::pageTitle(path), deleted.problem.detail));
        return {};
    }
    forgetPath(path);
    if (deleted.folder)
        notifyFolderChange({path}); // an empty folder (or one of folders only) has no file changes
    return deleted.trashPath;
}

QString Workspace::restore(const QString &trashPath)
{
    if (!m_vault)
        return {};
    const VaultPath path = m_vault->restore(trashPath, ChangeSource::User);
    if (path.isEmpty())
        Q_EMIT errorOccurred(tr("Could not restore the file: %1").arg(m_vault->errorString()));
    else if (const auto stat = m_vault->stat(path); stat && stat->isDir)
        notifyFolderChange({path});
    return path;
}

// ---- Journals ---------------------------------------------------------------------------------

QString Workspace::journalPath(const QString &date) const
{
    const QDate d = QDate::fromString(date, Qt::ISODate);
    if (!d.isValid())
        return {};
    return markdown::journalPathForDate(d, m_vault ? m_vault->config() : VaultConfig());
}

QString Workspace::journalFileFor(const QString &date) const
{
    if (!m_vault)
        return {};
    return notebook::journalFileFor(*m_vault, QDate::fromString(date, Qt::ISODate));
}

QVariantMap Workspace::periodicNote(const QString &period, const QString &date) const
{
    const auto p = periodic::parsePeriodName(period);
    const QDate d = QDate::fromString(date, Qt::ISODate);
    if (!m_vault || !p || !d.isValid())
        return {};
    const QDate start = periodic::periodStart(*p, d);
    const QString path = notebook::periodicFileFor(*m_vault, *p, d);
    if (!start.isValid() || path.isEmpty())
        return {};
    const QString tpl = periodic::templatePath(*p, m_vault->config());
    return {{u"period"_s, periodic::periodName(*p)},
            {u"start"_s, start.toString(Qt::ISODate)},
            {u"end"_s, periodic::periodEnd(*p, d).toString(Qt::ISODate)},
            {u"week"_s, *p == periodic::Period::Week ? periodic::isoWeek(start).week : 0},
            {u"path"_s, path},
            {u"exists"_s, m_vault->exists(path) || QFileInfo::exists(m_vault->absolutePath(path))},
            {u"label"_s, periodic::periodLabel(*p, start, dates::uiLocaleOr(m_language))},
            {u"template"_s, !tpl.isEmpty() && m_vault->exists(tpl) ? tpl : QString()}};
}

QVariantMap Workspace::periodicNoteOf(const QString &path) const
{
    if (!m_vault || path.isEmpty())
        return {};
    const auto note = periodic::periodicNoteFromPath(path, m_vault->config());
    if (!note)
        return {};
    QVariantMap out = periodicNote(periodic::periodName(note->period), note->start.toString(Qt::ISODate));
    // This file, also when another one of the period is preferred (two spellings of the folder).
    out.insert(u"path"_s, paths::normalize(path));
    out.insert(u"exists"_s, m_vault->exists(path) || QFileInfo::exists(m_vault->absolutePath(path)));
    return out;
}

QString Workspace::parsePeriod(const QString &period, const QString &text) const
{
    const auto p = periodic::parsePeriodName(period);
    if (!p)
        return {};
    const VaultConfig config = m_vault ? m_vault->config() : VaultConfig();
    const auto start =
            periodic::parsePeriodPhrase(*p, text, now(), config.weekStartsOn, dates::uiLocaleOr(m_language), &config);
    return start ? start->toString(Qt::ISODate) : QString();
}

QStringList Workspace::periodicNoteStarts(const QString &period, const QString &from, const QString &to) const
{
    QStringList out;
    const auto p = periodic::parsePeriodName(period);
    const QDate a = QDate::fromString(from, Qt::ISODate);
    const QDate b = QDate::fromString(to, Qt::ISODate);
    if (!m_vault || !p || !a.isValid() || !b.isValid() || a > b)
        return out;
    const VaultConfig &config = m_vault->config();
    const QDate first = periodic::periodStart(*p, a);
    const QList<FileStat> files = m_vault->markdownFiles();
    for (const FileStat &f : files) {
        const auto start = periodic::dateFromPath(*p, f.path, config);
        if (start && *start >= first && *start <= b)
            out.append(start->toString(Qt::ISODate));
    }
    out.removeDuplicates();
    std::ranges::sort(out);
    return out;
}

QString Workspace::ensureJournal(const QString &date)
{
    const QDate d = QDate::fromString(date, Qt::ISODate);
    if (!m_vault || !d.isValid())
        return {};
    const notebook::EnsuredJournal journal =
            notebook::ensureJournal(*m_vault, d, now(), dates::uiLocaleOr(m_language), ChangeSource::User);
    if (journal.path.isEmpty())
        Q_EMIT errorOccurred(tr("Could not create the journal page: %1").arg(journal.error));
    return journal.path;
}

QString Workspace::captureToJournal(const QString &text)
{
    const QString block = notebook::blockFromText(text);
    if (block.isEmpty() || !m_vault)
        return {};
    return appendToTodaysJournal(block);
}

QString Workspace::quickCapture(const QString &text)
{
    if (!m_vault)
        return {};
    const notebook::CaptureLine line =
            notebook::buildCaptureLine(text, now(), m_vault->config().weekStartsOn, dates::uiLocaleOr(m_language));
    if (line.kind == notebook::CaptureLine::Kind::Empty)
        return {};
    return appendToTodaysJournal(line.block);
}

QVariantMap Workspace::quickCapturePreview(const QString &text) const
{
    const dates::UiLocale locale = dates::uiLocaleOr(m_language);
    const QDateTime current = now();
    const notebook::CaptureLine line =
            notebook::buildCaptureLine(text, current, m_vault ? m_vault->config().weekStartsOn : Qt::Monday, locale);
    const bool dated = line.when.isValid();
    return {
            {u"kind"_s, notebook::captureKindName(line.kind)},
            {u"text"_s, line.text},
            {u"date"_s, dated ? line.when.date.toString(Qt::ISODate) : QString()},
            {u"time"_s, dated && line.when.time ? line.when.time->toString(u"HH:mm"_s) : QString()},
            {u"when"_s, dated ? dates::formatHuman(line.when, locale, current.date()) : QString()},
            {u"line"_s, line.block.section(u'\n', 0, 0)},
    };
}

QString Workspace::appendJournalBlocks(const QString &blocks)
{
    return appendToTodaysJournal(blocks);
}

QString Workspace::appendToTodaysJournal(const QString &block)
{
    if (!m_vault || block.trimmed().isEmpty())
        return {};
    const QString path = ensureJournal(now().date().toString(Qt::ISODate));
    if (path.isEmpty())
        return {};
    bool ok = false;
    const QString text = m_vault->readText(path, &ok);
    if (!ok)
        return {};
    if (isNotUtf8(*m_vault, path, text)) {
        qCWarning(lcWorkspace) << "Not appending to" << path << "- it is not UTF-8 text";
        return {};
    }
    // A template's empty last bullet is filled, the note's line ending kept (notebook/journals.h).
    const QString content = notebook::appendBlock(text, block);
    return writeFile(path, content) ? path : QString();
}

// ---- Sidebar lists ---------------------------------------------------------------------------

QStringList Workspace::storedList(const QString &key) const
{
    QStringList out;
    if (!m_vault)
        return out;
    const QJsonArray array = m_vault->store()->get(key).toArray();
    for (const auto &v : array) {
        if (v.isString())
            out.append(v.toString());
    }
    return out;
}

void Workspace::storeList(const QString &key, const QStringList &list)
{
    if (!m_vault)
        return;
    m_vault->store()->set(key, QJsonArray::fromStringList(list));
}

QVariantList Workspace::favorites() const
{
    return m_vault ? existingPageEntries(*m_vault, storedList(kFavorites)) : QVariantList();
}

QVariantList Workspace::recentPages() const
{
    return m_vault ? existingPageEntries(*m_vault, storedList(kRecentPages)) : QVariantList();
}

bool Workspace::isFavorite(const QString &path) const
{
    return storedList(kFavorites).contains(paths::normalize(path));
}

void Workspace::setFavorite(const QString &rawPath, bool favorite)
{
    const QString path = paths::normalize(rawPath);
    QStringList list = storedList(kFavorites);
    if (list.contains(path) == favorite || path.isEmpty())
        return;
    if (favorite)
        list.append(path);
    else
        list.removeAll(path);
    storeList(kFavorites, list);
    Q_EMIT favoritesChanged();
}

void Workspace::applicationStateChanged(Qt::ApplicationState state)
{
    m_github->setAppActive(state == Qt::ApplicationActive);
    m_calendars->setAppActive(state == Qt::ApplicationActive);
    if (state != Qt::ApplicationActive) {
        if (m_cacheKeeper) {
            // The editors' last edits first (their own flush on this signal may come after this
            // slot), merged into the index; then the index cache, not while the user is in the app.
            Q_EMIT saveOpenEditorsRequested();
            if (m_vault)
                m_vault->waitForWrites();
            m_cacheKeeper->saveIfDirty();
        }
        m_wasInactive = true;
        return;
    }
    m_backups->applicationActive();
#ifndef Q_OS_WASM
    if (std::exchange(m_wasInactive, false) && m_vault) {
        m_vault->rescan(); // emits changed() for what other programs did meanwhile
        // Android's background check may have armed what it read meanwhile: the app's set again.
        m_reminders->resendSoon();
    }
#endif
}

void Workspace::notePageOpened(const QString &rawPath)
{
    const QString path = paths::normalize(rawPath);
    if (!m_vault || path.isEmpty() || !m_vault->exists(path))
        return;
    QStringList list = storedList(kRecentPages);
    if (list.startsWith(path))
        return;
    list.removeAll(path);
    list.prepend(path);
    while (list.size() > MaxRecentPages)
        list.removeLast();
    storeList(kRecentPages, list);
    Q_EMIT recentPagesChanged();
}

QVariantList Workspace::foldState(const QString &path) const
{
    QVariantList out;
    if (!m_vault)
        return out;
    const QJsonArray lines = m_vault->store()->get(foldStateKey(paths::normalize(path))).toArray();
    for (const auto &v : lines) {
        if (v.isDouble() && v.toInt() >= 0)
            out.append(v.toInt());
    }
    return out;
}

void Workspace::setFoldState(const QString &rawPath, const QVariantList &lines)
{
    const QString path = paths::normalize(rawPath);
    if (!m_vault || path.isEmpty())
        return;
    QList<int> sorted;
    for (const QVariant &v : lines) {
        bool ok = false;
        if (const int line = v.toInt(&ok); ok && line >= 0 && !sorted.contains(line))
            sorted.append(line);
    }
    std::ranges::sort(sorted);
    if (sorted.isEmpty()) {
        m_vault->store()->remove(foldStateKey(path));
        return;
    }
    QJsonArray array;
    for (int line : std::as_const(sorted))
        array.append(line);
    m_vault->store()->set(foldStateKey(path), array);
}

void Workspace::forgetPath(const QString &path)
{
    const QString prefix = path + u'/';
    if (m_vault) {
        m_vault->store()->remove(foldStateKey(path));
        m_vault->store()->removePrefix(foldStateKey(prefix));
    }
    for (const auto &[key, changed] : kPageLists) {
        QStringList list = storedList(key);
        if (list.removeIf([&](const QString &p) { return p == path || p.startsWith(prefix); }) == 0)
            continue;
        storeList(key, list);
        Q_EMIT(this->*changed)();
    }
}

void Workspace::renamePathInLists(const QString &oldPath, const QString &newPath)
{
    if (m_vault) {
        LocalStore *store = m_vault->store();
        const QJsonValue folds = store->get(foldStateKey(oldPath));
        if (!folds.isUndefined()) {
            store->remove(foldStateKey(oldPath));
            store->set(foldStateKey(newPath), folds);
        }
    }
    for (const auto &[key, changed] : kPageLists) {
        QStringList list = storedList(key);
        const qsizetype i = list.indexOf(oldPath);
        if (i < 0)
            continue;
        list[i] = newPath;
        list.removeDuplicates();
        storeList(key, list);
        Q_EMIT(this->*changed)();
    }
}

QVariantList Workspace::switcherPages(const QString &query, int limit) const
{
    QVariantList out;
    if (!m_vault || limit <= 0)
        return out;
    QSet<QString> seen;
    const auto add = [&](const QString &path, const QString &alias) {
        if (seen.contains(path) || out.size() >= limit || paths::isIgnored(path))
            return;
        seen.insert(path);
        const QString folder = paths::dirname(path);
        QString subtitle = folder;
        if (!alias.isEmpty())
            subtitle = folder.isEmpty() ? alias : alias + u" · "_s + folder;
        const bool journal = !journalDate(path).isEmpty();
        // The page's own icon (docs/UI.md "Page icon and cover") in place of the file's.
        const markdown::PageIcon icon = pageIcon(path);
        const bool encrypted = markdown::isEncryptedNotePath(path);
        out.append(QVariantMap{{u"title"_s, encrypted ? m_encryption->pageName(path) : paths::pageTitle(path)},
                               {u"subtitle"_s, subtitle},
                               {u"icon"_s, icon.kind == markdown::PageIcon::Kind::App ? icon.name
                                           : journal                                  ? u"calendar"_s
                                           : encrypted                                ? u"lock"_s
                                                                                      : u"file-text"_s},
                               {u"emoji"_s, icon.kind == markdown::PageIcon::Kind::Emoji ? icon.name : QString()},
                               {u"path"_s, path}});
    };
    const QString q = query.trimmed();
    if (q.isEmpty()) {
        for (const QString &path : storedList(kRecentPages)) {
            if (m_vault->exists(path))
                add(path, {});
        }
    }
    if (m_index) {
        for (const PageSuggestion &s : m_index->suggestPages(q, limit))
            add(s.path, s.alias);
        // Encrypted pages (attachments to the index: their names only, docs/UI.md "Encrypted notes").
        if (!q.isEmpty() && out.size() < limit) {
            const QString key = text::foldKey(q);
            const QList<VaultPath> files = m_index->attachments();
            for (const VaultPath &path : files) {
                if (out.size() >= limit)
                    break;
                if (markdown::isEncryptedNotePath(path) && text::foldKey(paths::basename(path)).contains(key))
                    add(path, {});
            }
        }
    }
    return out;
}

} // namespace brulion::shell
#include "moc_workspace.cpp"
