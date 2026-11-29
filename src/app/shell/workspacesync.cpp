#include "workspacesync.h"

#include "pdfrenderpool.h"
#include "picturesize.h"
#include "workspace.h"

#include "canvas/canvas.h"
#include "dates/dates.h"
#include "log/categories.h"
#include "log/redact.h"
#include "devicefolder.h" // src/platform
#include "sync/encryptingtransport.h"
#include "sync/encryptionkeys.h"
#include "sync/foldertransport.h"
#include "sync/sync.h"
#include "sync/synchistory.h"
#include "util/paths.h"
#include "vault/localstore.h"
#include "vault/vault.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QHostAddress>
#include <QSysInfo>
#include <QUrl>
#include <QXmlStreamReader>

#include <algorithm>
#include <tuple>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

constexpr qint64 kDailyMs = 24LL * 60 * 60 * 1000;
/// A folder of this device: looked at every 5 minutes (Syncthing brings changes at any time; a
/// listing costs no network), edits handed on 5 s after the last one.
constexpr qint64 kFolderIntervalMs = 5LL * 60 * 1000;
constexpr qint64 kFolderDebounceMs = 5000;

QString isoOf(const QDateTime &time)
{
    return time.isValid() ? time.toLocalTime().toString(u"yyyy-MM-ddTHH:mm:ss"_s) : QString();
}

/// `url` (a Syncthing GUI address) names this machine: localhost, 127.0.0.0/8 or ::1.
bool isLoopbackUrl(const QString &url)
{
    const QString host = QUrl(url.trimmed()).host();
    return host == u"localhost" || QHostAddress(host).isLoopback();
}

} // namespace

QString defaultFolder(const QString &folder)
{
    const QString f = folder.trimmed();
    return f.isEmpty() ? u"Brulion"_s : f;
}

bool sameNextcloudAccount(const QString &url, const QString &user, const QString &otherUrl, const QString &otherUser)
{
    if (user.trimmed() != otherUser.trimmed())
        return false;
    const auto server = [](const QString &address) {
        const QString trimmed = address.trimmed();
        QUrl u(trimmed);
        if (u.scheme().isEmpty() && !trimmed.isEmpty())
            u = QUrl(u"https://"_s + trimmed);
        u = u.adjusted(QUrl::NormalizePathSegments | QUrl::RemoveUserInfo | QUrl::RemoveQuery | QUrl::RemoveFragment);
        const QString scheme = u.scheme().toLower();
        return std::tuple(scheme, u.host().toLower(), u.port(scheme == u"http" ? 80 : 443),
                          sync::trimTrailingSlashes(u.path()));
    };
    return !url.trimmed().isEmpty() && server(url) == server(otherUrl);
}

QString nextcloudRemote(const QString &url, const QString &user, const QString &folder)
{
    // As WorkspaceSync::rebuild() builds the client (davUrlFor()) and WebDavClient::identity().
    if (url.trimmed().isEmpty() || user.trimmed().isEmpty())
        return {};
    return user.trimmed() + u'@'
           + sync::trimTrailingSlashes(sync::nextcloudDavUrl(url.trimmed(), user.trimmed(), defaultFolder(folder)));
}

QString nextcloudRemoteFolder(const QString &url, const QString &user, const QString &remote)
{
    if (url.trimmed().isEmpty() || user.trimmed().isEmpty() || remote.isEmpty())
        return {};
    const QString base = sync::trimTrailingSlashes(sync::nextcloudDavUrl(url.trimmed(), user.trimmed(), QString()));
    const QString prefix = user.trimmed() + u'@' + base + u'/';
    if (!remote.startsWith(prefix) || remote.size() == prefix.size())
        return {};
    return QUrl::fromPercentEncoding(remote.mid(prefix.size()).toUtf8());
}

bool NextcloudSettings::isComplete() const
{
    return enabled && !url.trimmed().isEmpty() && !user.trimmed().isEmpty() && !password.isEmpty();
}

// ---- Syncthing config ---------------------------------------------------------------------------

std::optional<SyncthingSettings> parseSyncthingConfig(const QByteArray &xml)
{
    QXmlStreamReader reader(xml);
    SyncthingSettings out;
    QString address;
    bool tls = false;
    bool inGui = false;
    while (!reader.atEnd()) {
        reader.readNext();
        if (reader.isStartElement()) {
            const auto name = reader.name();
            if (name == u"gui" && !inGui) {
                inGui = true;
                tls = reader.attributes().value(u"tls"_s) == u"true";
            } else if (inGui && name == u"address") {
                address = reader.readElementText().trimmed();
            } else if (inGui && name == u"apikey") {
                out.apiKey = reader.readElementText().trimmed();
            }
        } else if (reader.isEndElement() && reader.name() == u"gui") {
            break;
        }
    }
    if (out.apiKey.isEmpty())
        return std::nullopt;
    if (!address.isEmpty() && !address.startsWith(u'/') && !address.startsWith(u"unix"_s)) {
        // A GUI listening on every interface is reached through this machine's loopback.
        if (address.startsWith(u"0.0.0.0:"_s))
            address = u"127.0.0.1"_s + address.mid(7);
        else if (address.startsWith(u"[::]:"_s))
            address = u"[::1]"_s + address.mid(4);
        else if (address.startsWith(u':'))
            address = u"127.0.0.1"_s + address;
        if (!address.contains(u"://"_s))
            address = (tls ? u"https://"_s : u"http://"_s) + address;
        out.url = address;
    }
    return out;
}

std::optional<SyncthingSettings> discoverSyncthingConfig()
{
#if defined(Q_OS_ANDROID) || defined(Q_OS_WASM)
    return std::nullopt;
#else
    const auto xdgFile = [](const char *variable, const QString &homeDefault) {
        const QString dir = qEnvironmentVariable(variable);
        return (dir.isEmpty() ? QDir::homePath() + homeDefault : dir) + u"/syncthing/config.xml"_s;
    };
    const QStringList files{xdgFile("XDG_STATE_HOME", u"/.local/state"_s), xdgFile("XDG_CONFIG_HOME", u"/.config"_s)};
    for (const QString &file : files) {
        QFile f(file);
        if (f.size() > 4 * 1024 * 1024 || !f.open(QIODevice::ReadOnly))
            continue;
        if (auto found = parseSyncthingConfig(f.readAll()))
            return found;
    }
    return std::nullopt;
#endif
}

// ---- WorkspaceSync --------------------------------------------------------------------------------

WorkspaceSync::WorkspaceSync(QObject *parent) : QObject(parent)
{
    m_syncthingTimer.setInterval(SyncthingPollMs);
    connect(&m_syncthingTimer, &QTimer::timeout, this, &WorkspaceSync::refreshSyncthing);
    // Progress arrives once per file: the UI gets at most four updates a second, and one a
    // second while syncing for the elapsed time. No timer runs while nothing syncs.
    m_liveTimer.setSingleShot(true);
    m_liveTimer.setInterval(250);
    connect(&m_liveTimer, &QTimer::timeout, this, &WorkspaceSync::updateLive);
    m_liveTick.setInterval(1000);
    connect(&m_liveTick, &QTimer::timeout, this, &WorkspaceSync::updateLive);
    m_startTimer.setSingleShot(true);
    m_startTimer.setInterval(StartDelayMs);
    connect(&m_startTimer, &QTimer::timeout, this, [this] {
        askKeyCheck();
        if (m_scheduler && m_automatic)
            m_scheduler->start(); // the first sync right away, then periodically
    });
    // qobject_cast, not qGuiApp: tests run without a QGuiApplication.
    if (auto *app = qobject_cast<QGuiApplication *>(QCoreApplication::instance())) {
        connect(app, &QGuiApplication::applicationStateChanged, this,
                [this](Qt::ApplicationState s) { setAppActive(s == Qt::ApplicationActive); });
    }
    m_syncthingStatus = { { u"enabled"_s, false }, { u"folder"_s, false } };
}

WorkspaceSync::~WorkspaceSync()
{
    teardown();
    m_syncthing.reset();
}

sync::HttpTransport *WorkspaceSync::transport()
{
    if (m_transport)
        return m_transport;
    if (!m_ownTransport)
        m_ownTransport = std::make_unique<sync::NetworkHttpTransport>();
    return m_ownTransport.get();
}

void WorkspaceSync::setTransport(sync::HttpTransport *transport)
{
    m_transport = transport;
    rebuild();
    rebuildSyncthing();
}

void WorkspaceSync::setDeviceName(const QString &name)
{
    if (m_deviceName == name.trimmed())
        return;
    m_deviceName = name.trimmed();
    rebuild();
}

QString WorkspaceSync::effectiveDeviceName() const
{
    if (!m_deviceName.isEmpty())
        return m_deviceName;
#if defined(Q_OS_ANDROID)
    return u"Android"_s;
#elif defined(Q_OS_WASM)
    return u"Przeglądarka"_s;
#else
    const QString host = QSysInfo::machineHostName();
    return host.isEmpty() || host == u"localhost" ? u"Komputer"_s : host;
#endif
}

QString WorkspaceSync::deviceName() const
{
    return sync::sanitizeDeviceName(effectiveDeviceName());
}

void WorkspaceSync::setClock(std::function<QDateTime()> clock)
{
    m_clock = std::move(clock);
    if (m_engine && m_clock)
        m_engine->setClock(m_clock);
}

void WorkspaceSync::setLanguage(const QString &language)
{
    m_language = language == u"en" ? u"en"_s : u"pl"_s;
    Q_EMIT statusChanged();
    refreshConflicts();
}

void WorkspaceSync::setAutomatic(bool on)
{
    if (m_automatic == on)
        return;
    m_automatic = on;
    rebuild();
}

void WorkspaceSync::setOnlineCheck(std::function<bool()> isOnline)
{
    m_onlineCheck = std::move(isOnline);
    if (m_scheduler && m_onlineCheck)
        m_scheduler->setOnlineCheck(m_onlineCheck);
}

void WorkspaceSync::setSyncthingDiscovery(bool on)
{
    m_discovery = on;
    rebuildSyncthing();
}

void WorkspaceSync::setNextcloud(const NextcloudSettings &settings)
{
    if (settings == m_nextcloud)
        return;
    m_nextcloud = settings;
    rebuild();
}

void WorkspaceSync::setDeviceFolder(const DeviceFolderSettings &settings)
{
    if (settings == m_deviceFolder)
        return;
    m_deviceFolder = settings;
    m_folderNotice.clear();
    rebuild();
}

void WorkspaceSync::setFolderOpener(FolderOpener opener)
{
    m_folderOpener = std::move(opener);
    rebuild();
}

void WorkspaceSync::setFolderSynchronous(bool on)
{
    m_folderSynchronous = on;
    if (m_folderTransport)
        m_folderTransport->setSynchronous(on);
}

QString WorkspaceSync::deviceFolderUrl() const
{
    return usesDeviceFolder() ? sync::deviceFolderUrl(sync::deviceFolderId(m_deviceFolder.address)) : QString();
}

void WorkspaceSync::setSyncthing(const SyncthingSettings &settings)
{
    if (settings == m_syncthingSettings)
        return;
    m_syncthingSettings = settings;
    rebuildSyncthing();
}

void WorkspaceSync::attach(Vault *vault)
{
    detach();
    m_vault = vault;
    if (vault)
        m_vaultConnection = connect(vault, &Vault::changed, this, &WorkspaceSync::onVaultChanged);
    openHistory();
    refreshConflicts();
    rebuild();
    rebuildSyncthing();
}

void WorkspaceSync::detach()
{
    teardown();
    m_sharedNotice.clear(); // the next notebook opened warns again
    m_syncthing.reset();
    m_syncthingTimer.stop();
    m_syncthingFolderId.clear();
    ++m_syncthingGeneration;
    QObject::disconnect(m_vaultConnection);
    m_vault = nullptr;
    m_syncthingStatus = { { u"enabled"_s, false }, { u"folder"_s, false } };
    Q_EMIT syncthingChanged();
    refreshConflicts();
    if (m_history) {
        m_history.reset();
        m_historyStore.reset();
        Q_EMIT historyChanged();
    }
}

void WorkspaceSync::teardown()
{
    const bool had = m_scheduler != nullptr;
    m_startTimer.stop();
    // The scheduler first (it drives the engine), then the engine (abandons a running run),
    // then the client its requests belong to.
    m_scheduler.reset();
    m_engine.reset();
    m_client.reset();
    m_encrypting.reset();
    m_keyCheck = KeyCheck::None;
    m_encryptedElsewhere = false;
    m_folderTransport.reset(); // (waits for the folder's operation in progress)
    suspendPdfReaders(false); // (a run abandoned: no runFinished)
    holdReadyIfIdle();
    m_liveTimer.stop();
    m_liveTick.stop();
    if (!m_live.isEmpty()) {
        m_live.clear();
        Q_EMIT liveChanged();
    }
    if (had) {
        Q_EMIT configurationChanged();
        Q_EMIT statusChanged();
    }
}

void WorkspaceSync::rebuild()
{
    teardown();
    if (usesDeviceFolder()) {
        // A folder of this device: Nextcloud's settings of the notebook wait meanwhile.
        if (!m_vault) {
            Q_EMIT configurationChanged();
            Q_EMIT statusChanged();
            return;
        }
        std::shared_ptr<sync::FolderStorage> storage = m_folderOpener ? m_folderOpener(m_deviceFolder.address)
                                                                      : platform::openDeviceFolder(m_deviceFolder.address);
        if (!storage) {
            if (m_folderNotice != m_deviceFolder.address) {
                m_folderNotice = m_deviceFolder.address;
                qCWarning(logging::lcSync).noquote()
                        << u"Folder sync: this device cannot reach the folder %1"_s.arg(m_deviceFolder.address);
            }
            Q_EMIT configurationChanged();
            Q_EMIT statusChanged();
            return;
        }
        const QString base = deviceFolderUrl();
        m_folderTransport = std::make_unique<sync::FolderDavTransport>(storage, base);
        m_folderTransport->setSynchronous(m_folderSynchronous);
        m_client = std::make_unique<sync::WebDavClient>(base, u"device"_s, QString(), m_folderTransport.get());
        // One request at a time: the folder's storage answers them one after another anyway.
        m_client->setListConcurrency(1);
        startEngine(kFolderIntervalMs, kFolderDebounceMs, false);
        qCInfo(logging::lcSync).noquote() << u"Folder sync: \"%1\" (%2)"_s.arg(m_deviceFolder.name, storage->describe());
        return;
    }
    if (m_vault && folderShared()) {
        // Two notebooks of this device in one server folder (0.3.1–0.3.5 could do that): every
        // sync would mix their notes, so none runs until one of them gets a folder of its own.
        const QString notice = m_nextcloud.sharedWith + u'\n' + defaultFolder(m_nextcloud.folder);
        if (notice != m_sharedNotice) {
            m_sharedNotice = notice;
            qCWarning(logging::lcSync).noquote()
                    << u"Nextcloud sync stopped: the notebook \"%1\" on this device also syncs with the server folder %2"_s
                               .arg(QFileInfo(m_nextcloud.sharedWith).fileName(), defaultFolder(m_nextcloud.folder));
            Q_EMIT folderSharingFound(sharedFolderText());
        }
    } else {
        m_sharedNotice.clear();
    }
    if (!m_vault || !m_nextcloud.isComplete() || folderShared()) {
        Q_EMIT configurationChanged();
        Q_EMIT statusChanged();
        return;
    }
    const QString base = currentDavUrl();
    sync::HttpTransport *toServer = transport();
    if (m_nextcloud.encrypted) {
        sync::encryption::Keys keys = sync::encryption::Keys::fromNotebookKey(m_nextcloud.notebookKey);
        if (!keys.isValid()) {
            // Encrypted, and this device has no key yet: nothing syncs until setUpEncryption().
            qCInfo(logging::lcSync).noquote() << u"Nextcloud sync: the server folder is encrypted and this device has "
                                                 u"no key for it yet"_s;
            Q_EMIT configurationChanged();
            Q_EMIT statusChanged();
            return;
        }
        m_encrypting = std::make_unique<sync::EncryptingTransport>(toServer, base, std::move(keys));
        toServer = m_encrypting.get();
    }
    m_client = std::make_unique<sync::WebDavClient>(base, m_nextcloud.user.trimmed(), m_nextcloud.password, toServer);
    const bool plain = !m_encrypting;
    startEngine(m_nextcloud.intervalMinutes > 0 ? qint64(m_nextcloud.intervalMinutes) * 60'000 : kDailyMs, 0, true);
    // Which account and folder (never the password): the first lines to look at in a log.
    const QUrl server = QUrl::fromUserInput(m_nextcloud.url.trimmed());
    qCInfo(logging::lcSync).noquote() << u"Nextcloud sync: user %1 at %2, folder %3, every %4%5"_s.arg(
            m_nextcloud.user.trimmed(),
            server.adjusted(QUrl::RemoveUserInfo | QUrl::RemoveQuery | QUrl::RemoveFragment).toString(),
            defaultFolder(m_nextcloud.folder),
            m_nextcloud.intervalMinutes > 0 ? u"%1 min"_s.arg(m_nextcloud.intervalMinutes) : u"day"_s,
            m_encrypting ? u", end-to-end encrypted"_s : QString());
    if (plain)
        checkNotEncrypted();
}

bool WorkspaceSync::keepsServerVersions() const
{
    // (Only a plain Nextcloud folder: an encrypted one's versions are ciphertext, a device folder has none.)
    return m_client && !m_encrypting && !m_folderTransport;
}

void WorkspaceSync::serverVersions(const QString &path, std::function<void(const QList<sync::FileVersion> &)> done)
{
    if (!keepsServerVersions()) {
        done({});
        return;
    }
    m_client->versions(path, [done = std::move(done)](const sync::VersionsResult &result) {
        done(result.error.isError() ? QList<sync::FileVersion>{} : result.versions);
    });
}

void WorkspaceSync::serverVersionText(const QString &path, const QString &id,
                                      std::function<void(bool, const QByteArray &)> done)
{
    if (!keepsServerVersions()) {
        done(false, {});
        return;
    }
    m_client->getVersion(path, id, [done = std::move(done)](const sync::GetResult &result) {
        done(!result.error.isError(), result.data);
    });
}

void WorkspaceSync::startEngine(qint64 intervalMs, qint64 debounceMs, bool needsNetwork)
{
    m_engine = std::make_unique<sync::SyncEngine>(m_vault.data(), m_client.get(), m_vault->store(), deviceName());
    if (m_clock)
        m_engine->setClock(m_clock);
    if (m_history)
        m_engine->setNextRunNumber(m_history->nextNumber());
    if (!needsNetwork)
        m_engine->setConcurrency(1);
    m_scheduler = std::make_unique<sync::SyncScheduler>(m_engine.get());
    m_scheduler->setHeld(m_held);
    m_scheduler->setInterval(intervalMs);
    if (debounceMs > 0)
        m_scheduler->setDebounce(debounceMs);
    if (!needsNetwork)
        m_scheduler->setOnlineCheck([] { return true; }); // a folder of this device: no network
    else if (m_onlineCheck)
        m_scheduler->setOnlineCheck(m_onlineCheck);
    else
        m_scheduler->useSystemNetworkInformation();
    connect(m_scheduler.get(), &sync::SyncScheduler::statusChanged, this, [this] {
        m_lastStatusText = statusText();
        Q_EMIT statusChanged();
        scheduleLive();
    });
    connect(m_scheduler.get(), &sync::SyncScheduler::progressChanged, this, &WorkspaceSync::scheduleLive);
    connect(m_scheduler.get(), &sync::SyncScheduler::runStarted, this, &WorkspaceSync::scheduleLive);
    // The run may replace, move or delete a PDF: no reader keeps one open meanwhile (Windows).
    connect(m_scheduler.get(), &sync::SyncScheduler::runStarted, this, [this] { suspendPdfReaders(true); });
    connect(m_scheduler.get(), &sync::SyncScheduler::runFinished, this, &WorkspaceSync::onRunFinished);
    // (Queued: the scheduler is still inside the run's end when it says so.)
    connect(m_scheduler.get(), &sync::SyncScheduler::runFinished, this, &WorkspaceSync::holdReadyIfIdle,
            Qt::QueuedConnection);
    connect(m_scheduler.get(), &sync::SyncScheduler::synced, this, &WorkspaceSync::onSynced);
    if (m_automatic)
        m_startTimer.start();
    Q_EMIT configurationChanged();
    Q_EMIT statusChanged();
}

void WorkspaceSync::suspendPdfReaders(bool suspend)
{
    if (suspend == m_pdfReadersSuspended)
        return;
    m_pdfReadersSuspended = suspend;
    if (suspend)
        pdfview::PdfReaderPool::instance().suspendIdle();
    else
        pdfview::PdfReaderPool::instance().resumeIdle();
}

void WorkspaceSync::notifyLocalChange()
{
    if (m_scheduler)
        m_scheduler->notifyLocalChange();
}

void WorkspaceSync::setAppActive(bool active)
{
    m_appActive = active;
    if (m_scheduler)
        m_scheduler->setAppActive(active);
    if (m_syncthing) {
        if (active) {
            refreshSyncthing();
            m_syncthingTimer.start();
        } else {
            m_syncthingTimer.stop();
        }
    }
}

void WorkspaceSync::onVaultChanged(const QList<VaultChange> &changes)
{
    if (m_scheduler)
        m_scheduler->notifyChanges(changes);
    const bool conflictTouched = std::ranges::any_of(changes, [](const VaultChange &c) {
        return c.path.contains(u"conflict", Qt::CaseInsensitive)
               || c.oldPath.contains(u"conflict", Qt::CaseInsensitive);
    });
    if (conflictTouched)
        refreshConflicts();
}

void WorkspaceSync::onSynced(const sync::SyncReport &report)
{
    refreshConflicts();
    if (!report.conflicts.isEmpty())
        Q_EMIT conflictsFound(int(report.conflicts.size()));
}

// ---- state --------------------------------------------------------------------------------------

QString WorkspaceSync::currentDavUrl() const
{
    return davUrlFor(m_nextcloud.url, m_nextcloud.user, m_nextcloud.folder);
}

QString WorkspaceSync::davUrlFor(const QString &url, const QString &user, const QString &folder) const
{
    if (url.trimmed().isEmpty() || user.trimmed().isEmpty())
        return {};
    return sync::nextcloudDavUrl(url.trimmed(), user.trimmed(), defaultFolder(folder));
}

bool WorkspaceSync::locked() const
{
    if (!m_vault || usesDeviceFolder() || !m_nextcloud.isComplete())
        return false;
    return m_nextcloud.encrypted ? !m_encrypting : m_encryptedElsewhere;
}

QString WorkspaceSync::state() const
{
    if (locked())
        return u"locked"_s;
    if (!m_scheduler)
        return m_vault && folderShared() ? u"error"_s : u"disabled"_s;
    const sync::SyncStatus s = m_scheduler->status();
    // Started by hand only (not automatic): between runs it is idle, not "disabled".
    if (s.state == sync::SyncState::Disabled)
        return s.lastErrorCode.isEmpty() ? u"idle"_s : u"error"_s;
    return sync::syncStateName(s.state);
}

QString WorkspaceSync::human(const QDateTime &time) const
{
    if (!time.isValid())
        return {};
    const QDateTime local = time.toLocalTime();
    const QDate today = (m_clock ? m_clock() : QDateTime::currentDateTime()).date();
    return dates::formatHuman(DateSpec{ local.date(), QTime(local.time().hour(), local.time().minute()) },
                              m_language == u"en" ? dates::UiLocale::English : dates::UiLocale::Polish, today);
}

QString WorkspaceSync::errorText(const QString &code, const QString &fallback) const
{
    if (usesDeviceFolder()) {
        // The folder of this device: its answers mean other things than a server's.
        const QString name = m_deviceFolder.name;
        if (code == u"forbidden")
            return tr("Brulion no longer has access to the folder “%1”. Choose it again in Settings → Sync.").arg(name);
        if (code == u"not-found")
            return tr("The folder “%1” is gone. Choose it again in Settings → Sync.").arg(name);
        if (code == u"server")
            return tr("The folder “%1” cannot be reached (a memory card taken out?). Brulion will try again later.")
                    .arg(name);
        if (code == u"timeout" || code == u"stalled")
            return tr("The folder “%1” stopped answering, so the sync was stopped. Brulion will try again.").arg(name);
        if (code == u"remote-empty")
            return tr("Sync paused: the folder “%1” is empty although it was synced before.").arg(name);
        if (code == u"insufficient-storage")
            return tr("There is no space left on the storage of the folder “%1”.").arg(name);
    }
    if (code == u"auth")
        return tr("Wrong user name or app password.");
    if (code == u"forbidden")
        return tr("The server refused access to the folder.");
    if (code == u"not-found")
        return tr("The folder was not found on the server.");
    if (code == u"network")
        return tr("Cannot reach the server. Check the address and the connection.");
    if (code == u"timeout")
        return tr("The server did not answer in time.");
    if (code == u"parse")
        return tr("This address does not lead to a WebDAV folder. Check the server address.");
    if (code == u"insufficient-storage")
        return tr("There is no space left on the server.");
    if (code == u"oversized")
        return tr("The server sent more data than Brulion accepts, so the sync was stopped. Check the folder on the "
                  "server.");
    if (code == u"server")
        return tr("The server reported an error. Brulion will try again later.");
    if (code == u"stalled")
        return tr("The server stopped answering, so the sync was stopped. Brulion will try again.");
    if (code == u"local-empty")
        return tr("Sync paused: the notebook folder looks empty although it was synced before.");
    if (code == u"remote-empty")
        return tr("Sync paused: the folder on the server is empty although it was synced before.");
    if (code == u"vault-unavailable")
        return tr("The notebook folder is not available (an unmounted card or drive?).");
    if (code == u"other-process")
        return tr("The background check is syncing this notebook right now. Brulion will try again shortly.");
    if (code == u"needs-confirmation" || code == u"files") {
        const std::optional<sync::SyncReport> report = m_scheduler ? m_scheduler->status().lastReport : std::nullopt;
        if (code == u"files")
            return tr("%n file(s) could not be synced.", "", report ? int(report->errors.size()) : 0);
        const int n = report ? int(report->pendingDeletions.size()) : 0;
        return tr("%n file(s) would be deleted. Confirm in the sync center.", "", n);
    }
    return fallback.isEmpty() ? tr("Sync failed.") : logging::redact(fallback);
}

QString WorkspaceSync::sharedFolderText() const
{
    return tr("Not syncing: the notebook “%1” on this device syncs with the same server folder “%2”. Choose "
              "another folder for one of them in the Nextcloud settings.")
            .arg(QFileInfo(m_nextcloud.sharedWith).fileName(), defaultFolder(m_nextcloud.folder));
}

QString WorkspaceSync::folderSharedWith() const
{
    return folderShared() ? QFileInfo(m_nextcloud.sharedWith).fileName() : QString();
}

QString WorkspaceSync::statusText() const
{
    const bool folder = usesDeviceFolder();
    if (folder) {
        if (!m_scheduler) {
            return m_vault ? tr("This device cannot reach the folder “%1”.").arg(m_deviceFolder.name)
                           : tr("No notebook open");
        }
    } else if (!m_nextcloud.isComplete()) {
        return m_nextcloud.enabled ? tr("Nextcloud is not set up completely") : QString();
    }
    if (locked() && m_encryptedElsewhere)
        return tr("The server folder is encrypted: turn on “Encrypt on the server” in the sync settings and enter its password");
    if (locked())
        return tr("The server folder is encrypted: enter its password in the sync settings");
    if (!m_scheduler)
        return m_vault && folderShared() ? sharedFolderText() : tr("No notebook open");
    const sync::SyncStatus s = m_scheduler->status();
    switch (s.state) {
    case sync::SyncState::Syncing:
        if (s.abandoning)
            return folder ? tr("Stopping: the folder is not answering…") : tr("Stopping: the server is not answering…");
        if (s.stalled) {
            return folder ? tr("The folder has not answered for %1…").arg(durationText(s.stalledMs))
                          : tr("The server has not answered for %1…").arg(durationText(s.stalledMs));
        }
        if (!s.progress)
            return tr("Connecting…");
        switch (s.progress->phase) {
        case sync::SyncProgress::Phase::Connecting: return tr("Connecting…");
        case sync::SyncProgress::Phase::Listing:
            return folder ? tr("Checking files in the folder “%1”…").arg(m_deviceFolder.name)
                          : tr("Checking files on the server…");
        case sync::SyncProgress::Phase::ListingLocal: return tr("Checking files on this device…");
        case sync::SyncProgress::Phase::Comparing: return tr("Comparing changes…");
        case sync::SyncProgress::Phase::Syncing:
            if (s.progress->total > 0)
                return tr("Syncing… %1 of %2 checked").arg(s.progress->done).arg(s.progress->total);
            return tr("Syncing…");
        case sync::SyncProgress::Phase::Saving: return tr("Saving the sync state…");
        case sync::SyncProgress::Phase::Done: return tr("Syncing…");
        }
        return tr("Syncing…");
    case sync::SyncState::Offline:
        return tr("Offline — will sync later");
    case sync::SyncState::Error:
        return errorText(s.lastErrorCode, s.lastError);
    case sync::SyncState::Idle:
    case sync::SyncState::Disabled:
        if (!s.lastErrorCode.isEmpty())
            return errorText(s.lastErrorCode, s.lastError);
        return s.lastSync.isValid() ? tr("Synced %1").arg(human(s.lastSync)) : tr("Not synced yet");
    }
    return {};
}

QString WorkspaceSync::lastSync() const
{
    return m_scheduler ? isoOf(m_scheduler->status().lastSync) : QString();
}

QString WorkspaceSync::lastSyncText() const
{
    return m_scheduler ? human(m_scheduler->status().lastSync) : QString();
}

QString WorkspaceSync::lastError() const
{
    if (!m_scheduler)
        return m_vault && folderShared() ? sharedFolderText() : QString();
    const sync::SyncStatus s = m_scheduler->status();
    return s.lastErrorCode.isEmpty() && s.lastError.isEmpty() ? QString() : errorText(s.lastErrorCode, s.lastError);
}

QString WorkspaceSync::lastErrorCode() const
{
    if (!m_scheduler)
        return m_vault && folderShared() ? u"folder-shared"_s : QString();
    return m_scheduler->status().lastErrorCode;
}

qreal WorkspaceSync::progress() const
{
    if (!m_scheduler)
        return -1;
    const sync::SyncStatus s = m_scheduler->status();
    if (s.state != sync::SyncState::Syncing || !s.progress || s.progress->total <= 0
        || s.progress->phase != sync::SyncProgress::Phase::Syncing)
        return -1;
    return std::clamp(qreal(s.progress->done) / qreal(s.progress->total), 0.0, 1.0);
}

QString WorkspaceSync::nextSync() const
{
    return m_scheduler ? isoOf(m_scheduler->status().nextSync) : QString();
}

QVariantMap WorkspaceSync::lastReport() const
{
    if (!m_scheduler)
        return {};
    const sync::SyncStatus status = m_scheduler->status();
    if (!status.lastReport)
        return {};
    const sync::SyncReport &r = *status.lastReport;
    QVariantList errors;
    for (const sync::SyncFileError &e : r.errors)
        errors.append(QVariantMap{{u"path"_s, e.path},
                                  {u"code"_s, e.code},
                                  {u"text"_s, fileErrorText(e.code, e.status)},
                                  {u"message"_s, logging::redact(e.message)}});
    return {
            {u"uploaded"_s, r.uploaded},
            {u"downloaded"_s, r.downloaded},
            {u"merged"_s, r.merged},
            {u"deletedLocal"_s, r.deletedLocal},
            {u"deletedRemote"_s, r.deletedRemote},
            {u"foldersCreated"_s, r.foldersCreated},
            {u"foldersDeleted"_s, r.foldersDeleted},
            {u"foldersMoved"_s, r.foldersMoved},
            {u"foldersMovedHere"_s, r.foldersMovedHere},
            {u"filesMoved"_s, r.filesMoved},
            {u"filesMovedHere"_s, r.filesMovedHere},
            {u"conflicts"_s, int(r.conflicts.size())},
            {u"conflictPaths"_s, r.conflicts},
            {u"errors"_s, errors},
            {u"skipped"_s, r.skipped},
            {u"changes"_s, r.changeCount()},
            {u"started"_s, isoOf(r.started)},
            {u"finished"_s, isoOf(r.finished)},
            {u"cancelled"_s, r.cancelled},
            {u"failed"_s, r.failed()},
            {u"failure"_s, r.failed() ? errorText(r.failureCode(), r.failureMessage()) : QString()},
    };
}

bool WorkspaceSync::needsConfirmation() const
{
    if (!m_scheduler)
        return false;
    const sync::SyncStatus status = m_scheduler->status();
    return status.lastReport && status.lastReport->needsConfirmation;
}

QVariantList WorkspaceSync::pendingDeletions() const
{
    QVariantList out;
    if (!needsConfirmation())
        return out;
    const sync::SyncStatus status = m_scheduler->status();
    for (const sync::SyncChange &c : status.lastReport->pendingDeletions)
        out.append(QVariantMap{ { u"path"_s, c.path }, { u"action"_s, sync::syncActionName(c.action) } });
    return out;
}

QVariantMap WorkspaceSync::appStatus() const
{
    return { { u"state"_s, state() }, { u"text"_s, statusText() }, { u"lastSync"_s, lastSync() } };
}

// ---- actions ------------------------------------------------------------------------------------

void WorkspaceSync::checkNotEncrypted()
{
    // Nothing syncs until the folder is known not to be another device's encrypted notebook:
    // its encrypted names would come down as files, this device's notes go up in plain text.
    // Asked when the first run is wanted (askKeyCheck()), not while the settings are typed.
    m_keyCheck = KeyCheck::Waiting;
    m_scheduler->setHeld(true);
}

void WorkspaceSync::askKeyCheck()
{
    if (m_keyCheck != KeyCheck::Waiting || !m_client)
        return;
    m_keyCheck = KeyCheck::Asking;
    m_client->stat(QString(sync::encryption::KeyFilePath), [this](const sync::StatResult &key) {
        m_keyCheck = KeyCheck::Done;
        m_encryptedElsewhere = key.entry.has_value();
        if (m_encryptedElsewhere)
            qCWarning(logging::lcSync).noquote()
                    << u"Nextcloud sync stopped: the server folder is end-to-end encrypted, and encryption is off here"_s;
        else if (m_scheduler)
            m_scheduler->setHeld(m_held); // (an unanswered check: the run fails or works as it would)
        Q_EMIT configurationChanged();
        Q_EMIT statusChanged();
    });
}

void WorkspaceSync::holdSync(std::function<void()> ready)
{
    m_held = true;
    m_holdReady = std::move(ready);
    if (m_scheduler)
        m_scheduler->setHeld(true);
    holdReadyIfIdle();
}

void WorkspaceSync::holdReadyIfIdle()
{
    if (!m_holdReady || (m_scheduler && m_scheduler->isRunning()))
        return;
    QMetaObject::invokeMethod(this, std::exchange(m_holdReady, {}), Qt::QueuedConnection);
}

void WorkspaceSync::releaseSync()
{
    m_held = false;
    m_holdReady = {};
    if (m_scheduler)
        m_scheduler->setHeld(syncBlocked());
}

bool WorkspaceSync::syncBlocked() const
{
    return (m_keyCheck == KeyCheck::Waiting || m_keyCheck == KeyCheck::Asking) || m_encryptedElsewhere;
}

void WorkspaceSync::syncNow()
{
    askKeyCheck();
    if (!m_scheduler) {
        // Not even by hand while another notebook syncs with the folder: a confirmation would be
        // one click from mixing two notebooks for good; another folder is one step away.
        if (m_vault && folderShared())
            Q_EMIT errorOccurred(sharedFolderText());
        else if (m_nextcloud.enabled && !m_nextcloud.isComplete())
            Q_EMIT errorOccurred(tr("Nextcloud is not set up completely: server, user and app password are needed."));
        return;
    }
    m_scheduler->syncNow();
}

void WorkspaceSync::confirmDeletions(const QStringList &expectedPaths)
{
    if (!m_scheduler || !needsConfirmation())
        return;
    // The list may have changed since the user looked at it (another run planned other
    // deletions while the dialog was open): never confirm what was not shown.
    const sync::SyncStatus status = m_scheduler->status();
    QStringList pending;
    for (const sync::SyncChange &c : status.lastReport->pendingDeletions)
        pending.append(c.path);
    QStringList expected = expectedPaths;
    pending.sort();
    expected.sort();
    if (!expectedPaths.isEmpty() && pending != expected) {
        Q_EMIT errorOccurred(tr("The list of files to delete has changed. Check it again."));
        Q_EMIT statusChanged();
        return;
    }
    m_scheduler->syncNowConfirmingDeletions();
}

void WorkspaceSync::downloadFromServer()
{
    if (!m_scheduler) {
        syncNow(); // says why nothing syncs
        return;
    }
    m_scheduler->syncNowStartingOver();
}

void WorkspaceSync::cancelSync()
{
    if (m_engine && m_engine->isSyncing())
        m_engine->cancel(); // stops between files; what is done stays synced
}

void WorkspaceSync::testConnection(const QString &url, const QString &user, const QString &password,
                                   const QString &folder)
{
    const QString base = davUrlFor(url, user, folder);
    if (base.isEmpty()) {
        Q_EMIT connectionTested(false, tr("Enter the server address and the user name."));
        return;
    }
    // The stored app password belongs to the saved server and user: it is never sent to another
    // address typed into the form (a typo, a look-alike host).
    const bool sameAccount = sameNextcloudAccount(url, user, m_nextcloud.url, m_nextcloud.user);
    const QString secret = !password.isEmpty() ? password : sameAccount ? m_nextcloud.password : QString();
    if (secret.isEmpty()) {
        Q_EMIT connectionTested(false, tr("Enter an app password."));
        return;
    }
    auto *client = new sync::WebDavClient(base, user.trimmed(), secret, transport(), this);
    ++m_testing;
    Q_EMIT testingChanged();
    client->test([this, client](const sync::WebDavTestResult &result) {
        if (result.ok) {
            // A folder encrypted by another device: never synced without its key.
            client->stat(QString(sync::encryption::KeyFilePath), [this, client](const sync::StatResult &key) {
                client->deleteLater();
                --m_testing;
                Q_EMIT testingChanged();
                if (key.entry && !m_nextcloud.encrypted)
                    Q_EMIT connectionTested(true, tr("Connected. This folder is encrypted: turn on “Encrypt on the "
                                                     "server” and enter its password."));
                else
                    Q_EMIT connectionTested(true, tr("Connected. The folder is ready for syncing."));
            });
            return;
        }
        client->deleteLater();
        --m_testing;
        Q_EMIT testingChanged();
        // A missing folder is created by the first sync: the account works.
        if (result.error.is(sync::WebDavErrorCode::NotFound)) {
            Q_EMIT connectionTested(true, tr("Connected. The folder will be created by the first sync."));
            return;
        }
        Q_EMIT connectionTested(false, errorText(sync::errorCodeName(result.error.code), result.error.message));
    });
}

// ---- Syncthing ----------------------------------------------------------------------------------

void WorkspaceSync::rebuildSyncthing()
{
    m_syncthing.reset();
    m_syncthingTimer.stop();
    m_syncthingFolderId.clear();
    ++m_syncthingGeneration;
    const bool folderMarker = m_vault && QFileInfo::exists(m_vault->rootPath() + u"/.stfolder"_s);
    m_syncthingStatus = { { u"enabled"_s, false }, { u"folder"_s, folderMarker } };
    if (m_vault) {
        SyncthingSettings settings = m_syncthingSettings;
        // This machine's key goes to this machine's Syncthing only (its config's address, loopback):
        // an address typed into the settings may be another device's, which must never learn it.
        if (settings.apiKey.isEmpty() && m_discovery) {
            if (const auto found = discoverSyncthingConfig();
                found && (settings.url.isEmpty() || settings.url == found->url || isLoopbackUrl(settings.url))) {
                settings.apiKey = found->apiKey;
                if (settings.url.isEmpty())
                    settings.url = found->url;
            }
        }
        if (!settings.apiKey.isEmpty()) {
            m_syncthing = std::make_unique<sync::SyncthingClient>(settings.apiKey, transport(), settings.url);
            m_syncthing->setHome(QDir::homePath());
            m_syncthingStatus.insert(u"enabled"_s, true);
            m_syncthingStatus.insert(u"state"_s, u"unknown"_s);
        } else if (folderMarker) {
            m_syncthingStatus.insert(u"text"_s, tr("Shared with Syncthing. Add its API key to see the sync status."));
        }
    }
    Q_EMIT syncthingChanged();
    if (m_syncthing) {
        refreshSyncthing();
        if (m_appActive)
            m_syncthingTimer.start();
    }
}

void WorkspaceSync::refreshSyncthing()
{
    if (!m_syncthing || !m_vault)
        return;
    const int generation = ++m_syncthingGeneration;
    const QPointer<WorkspaceSync> self(this);
    const auto applyStatus = [self, generation](const sync::SyncthingStatus &st, const QString &label) {
        if (!self || generation != self->m_syncthingGeneration)
            return;
        QVariantMap m = self->m_syncthingStatus;
        m.insert(u"state"_s, st.state);
        m.insert(u"completion"_s, st.completion);
        m.insert(u"needBytes"_s, st.needBytes);
        m.insert(u"globalBytes"_s, st.globalBytes);
        m.insert(u"connected"_s, st.connected.value_or(-1));
        m.insert(u"errors"_s, st.errors);
        m.insert(u"folderId"_s, st.folderId);
        m.insert(u"folderLabel"_s, label);
        m.insert(u"error"_s, st.error);
        QString text;
        if (st.state == u"offline")
            text = tr("Syncthing is not running on this device.");
        else if (st.state == u"error" || st.errors > 0)
            text = tr("Syncthing reports errors in this folder.");
        else if (st.state == u"syncing" || st.state == u"sync-preparing")
            text = tr("Syncthing is syncing (%1 %).").arg(QString::number(st.completion, 'f', 0));
        else if (st.state == u"scanning")
            text = tr("Syncthing is scanning the folder.");
        else if (st.connected && *st.connected == 0)
            text = tr("Up to date. No other device is connected right now.");
        else if (st.connected)
            text = tr("Up to date with %n device(s).", "", *st.connected);
        else
            text = tr("Up to date.");
        m.insert(u"text"_s, text);
        if (m != self->m_syncthingStatus) {
            self->m_syncthingStatus = m;
            Q_EMIT self->syncthingChanged();
        }
    };
    if (!m_syncthingFolderId.isEmpty()) {
        const QString label = m_syncthingStatus.value(u"folderLabel"_s).toString();
        m_syncthing->status(m_syncthingFolderId,
                            [applyStatus, label](const sync::SyncthingStatus &st) { applyStatus(st, label); });
        return;
    }
    m_syncthing->findFolderForPath(m_vault->rootPath(), [self, generation, applyStatus](
                                                                const std::optional<sync::SyncthingFolder> &folder,
                                                                const sync::SyncthingError &error) {
        if (!self || generation != self->m_syncthingGeneration || !self->m_syncthing)
            return;
        if (error.isError() || !folder) {
            QVariantMap m = self->m_syncthingStatus;
            m.insert(u"state"_s, error.isError() ? u"offline"_s : u"not-shared"_s);
            m.insert(u"error"_s, error.message);
            m.insert(u"text"_s, error.isError()
                                        ? (error.status == 401 || error.status == 403
                                                   ? tr("Syncthing refused the API key.")
                                                   : tr("Syncthing is not running on this device."))
                                        : tr("This notebook folder is not shared in Syncthing."));
            if (m != self->m_syncthingStatus) {
                self->m_syncthingStatus = m;
                Q_EMIT self->syncthingChanged();
            }
            return;
        }
        self->m_syncthingFolderId = folder->id;
        self->m_syncthingStatus.insert(u"folderLabel"_s, folder->label);
        const QString label = folder->label;
        self->m_syncthing->status(folder->id,
                                  [applyStatus, label](const sync::SyncthingStatus &st) { applyStatus(st, label); });
    });
}

// ---- conflicts ----------------------------------------------------------------------------------

void WorkspaceSync::refreshConflicts()
{
    QVariantList list;
    if (m_vault) {
        for (const sync::ConflictCopy &c : sync::findConflicts(m_vault->files())) {
            const QDateTime time = QDateTime::fromString(c.time, Qt::ISODate);
            list.append(QVariantMap{
                    {u"original"_s, c.original},
                    {u"copy"_s, c.copy},
                    {u"title"_s, paths::pageTitle(c.original)},
                    {u"time"_s, c.time},
                    {u"when"_s, human(time)},
                    {u"device"_s, c.device},
                    {u"source"_s, c.source == sync::ConflictCopy::Source::Syncthing ? u"syncthing"_s : u"brulion"_s},
                    {u"text"_s, sync::isSyncTextPath(c.copy)},
                    // A canvas (docs/SYNTAX.md §2 "Canvases"): merged card by card, never by lines.
                    {u"canvas"_s, canvas::isCanvasPath(c.original)},
                    // (The 4 KB head of each, cached by modification time and size.)
                    {u"drawing"_s, editor::localFileIsDrawing(m_vault->absolutePath(c.copy))
                                           || editor::localFileIsDrawing(m_vault->absolutePath(c.original))},
            });
        }
    }
    if (list == m_conflicts)
        return;
    m_conflicts = list;
    Q_EMIT conflictsChanged();
}

QStringList WorkspaceSync::conflictCopies() const
{
    QStringList copies;
    copies.reserve(m_conflicts.size());
    for (const QVariant &v : m_conflicts)
        copies.append(v.toMap().value(u"copy"_s).toString());
    return copies;
}

std::optional<QVariantMap> WorkspaceSync::conflictFor(const QString &copy) const
{
    const QString c = paths::normalize(copy);
    for (const QVariant &v : m_conflicts) {
        const QVariantMap m = v.toMap();
        if (m.value(u"copy"_s).toString() == c)
            return m;
    }
    return std::nullopt;
}

QVariantMap WorkspaceSync::conflictDetails(const QString &copy)
{
    const std::optional<QVariantMap> conflict = conflictFor(copy);
    if (!conflict || !m_vault)
        return {};
    QVariantMap out = *conflict;
    if (out.value(u"text"_s).toBool()) {
        bool ok = false;
        out.insert(u"ours"_s, m_vault->readText(out.value(u"original"_s).toString(), &ok));
        out.insert(u"originalExists"_s, ok);
        out.insert(u"theirs"_s, m_vault->readText(out.value(u"copy"_s).toString()));
    }
    return out;
}

bool WorkspaceSync::resolveConflict(const QString &original, const QString &copy, const QString &mergedText)
{
    const std::optional<QVariantMap> conflict = conflictFor(copy);
    const QString o = paths::normalize(original);
    // Only real conflict copies of this original are removed (never an ordinary note).
    if (!m_vault || !conflict || conflict->value(u"original"_s).toString() != o)
        return false;
    bool ok = false;
    const QString current = m_vault->readText(o, &ok);
    // The text being replaced stays in the history (the user is told so), also when the note
    // was edited minutes ago.
    if ((!ok || current != mergedText) && !writeTextKeepingHistory(*m_vault, o, mergedText)) {
        Q_EMIT errorOccurred(tr("Could not save %1: %2").arg(paths::pageTitle(o), m_vault->errorString()));
        return false;
    }
    return discardConflictCopy(copy);
}

bool WorkspaceSync::resolveConflictBytes(const QString &original, const QString &copy, const QByteArray &bytes,
                                         bool removeCopy)
{
    const std::optional<QVariantMap> conflict = conflictFor(copy);
    const QString o = paths::normalize(original);
    // Only real conflict copies of this original are removed (never an ordinary file).
    if (!m_vault || !conflict || conflict->value(u"original"_s).toString() != o)
        return false;
    bool ok = false;
    const QByteArray current = m_vault->readBinary(o, &ok);
    QString error;
    if ((!ok || current != bytes) && !writeBytesKeepingHistory(*m_vault, o, bytes, ChangeSource::User, &error)) {
        Q_EMIT errorOccurred(tr("Could not save %1: %2").arg(paths::pageTitle(o), error));
        return false;
    }
    return !removeCopy || discardConflictCopy(copy);
}

bool WorkspaceSync::discardConflictCopy(const QString &copy)
{
    const std::optional<QVariantMap> conflict = conflictFor(copy);
    if (!m_vault || !conflict)
        return false;
    if (!m_vault->remove(conflict->value(u"copy"_s).toString(), ChangeSource::User)) {
        Q_EMIT errorOccurred(tr("Could not move the conflict copy to the trash: %1").arg(m_vault->errorString()));
        return false;
    }
    refreshConflicts();
    return true;
}

} // namespace brulion::shell
