#include "sync/syncengine.h"

#include "sync/syncrun_p.h"
#include "sync/util_p.h"
#include "sync/webdavclient.h"
#include "util/paths.h"
#include "vault/localstore.h"
#include "vault/vault.h"
#include "vault/vaultconfig.h"

#include <QJsonObject>
#include <QSet>

#include <algorithm>
#include <initializer_list>

using namespace Qt::StringLiterals;

namespace brulion::sync {

namespace {

/// paths::isIgnored(), with hidden (dot) segments compared in any letter case: on
/// case-insensitive storage (Android shared storage, FAT, Windows, macOS) a remote
/// ".GIT/hooks/x" or ".Obsidian/plugins/…" would land in the real ignored folder (code that
/// git or Obsidian runs). Visible names keep their case ("Import/Logseq/…" is a notes folder).
bool isIgnoredAnyCase(const VaultPath &path)
{
    if (paths::isIgnored(path))
        return true;
    QStringList segments = path.split(u'/');
    for (QString &segment : segments) {
        if (segment.startsWith(u'.'))
            segment = segment.toLower();
    }
    const QString lowered = segments.join(u'/');
    return lowered != path && paths::isIgnored(lowered);
}

} // namespace

bool isSyncTextPath(const VaultPath &path)
{
    static const QSet<QString> textExtensions = {
        u"md"_s, u"markdown"_s, u"txt"_s, u"json"_s, u"csv"_s, u"canvas"_s,
        u"css"_s, u"ics"_s, u"opml"_s, u"html"_s, u"svg"_s,
    };
    const QString name = paths::basename(path);
    const qsizetype dot = name.lastIndexOf(u'.');
    return dot > 0 && textExtensions.contains(name.mid(dot + 1).toLower());
}

bool isSyncablePath(const VaultPath &path)
{
    const VaultPath p = paths::normalize(path);
    if (p.isEmpty())
        return false;
    if (isNotebookSettingsFile(p) || isCommentPath(p))
        return true;
    return !isIgnoredAnyCase(p);
}

std::optional<QString> decodeSyncText(const QByteArray &bytes)
{
    return detail::decodeUtf8Strict(bytes, true);
}

SyncPlan planSync(const SyncFacts &f)
{
    if (!f.known) {
        if (f.local && f.remote)
            return SyncPlan::Reconcile;
        if (f.local)
            return SyncPlan::Upload;
        if (f.remote)
            return SyncPlan::Download;
        return SyncPlan::Forget;
    }
    if (f.local && f.remote) {
        if (f.localChanged && f.remoteChanged)
            return SyncPlan::Reconcile;
        if (f.localChanged)
            return SyncPlan::Upload;
        if (f.remoteChanged)
            return SyncPlan::Download;
        return SyncPlan::Noop;
    }
    if (f.local)
        return f.localChanged ? SyncPlan::Upload : SyncPlan::DeleteLocal;
    if (f.remote)
        return f.remoteChanged ? SyncPlan::Download : SyncPlan::DeleteRemote;
    return SyncPlan::Forget;
}

QList<QStringList> groupByCase(const QStringList &sortedPaths, const std::function<bool(const VaultPath &)> &isLocal,
                               const std::function<bool(const VaultPath &)> &isRemote)
{
    QList<QStringList> groups;
    QHash<QString, qsizetype> groupOf;
    for (const VaultPath &path : sortedPaths) {
        const QString key = path.toLower();
        const auto it = groupOf.constFind(key);
        if (it == groupOf.cend()) {
            groupOf.insert(key, groups.size());
            groups.append(QStringList{path});
        } else {
            groups[*it].append(path);
        }
    }
    const auto rank = [&](const VaultPath &p) { return isLocal(p) && !isRemote(p) ? 0 : 1; };
    for (QStringList &group : groups) {
        if (group.size() > 1) {
            std::ranges::stable_sort(group, [&](const VaultPath &a, const VaultPath &b) {
                const int ra = rank(a);
                const int rb = rank(b);
                return ra != rb ? ra < rb : a < b;
            });
        }
    }
    return groups;
}

// ---------------------------------------------------------------------------------------------
// SyncEngine
// ---------------------------------------------------------------------------------------------

QString SyncEngine::stateKey(const VaultPath &path)
{
    return u"sync/state/"_s + path;
}

QString SyncEngine::baseKey(const VaultPath &path)
{
    return u"sync/base/"_s + path;
}

QString SyncEngine::folderKey(const VaultPath &path)
{
    return u"sync/folder/"_s + path;
}

QString SyncEngine::renamedKey(const VaultPath &path)
{
    return u"sync/renamed/"_s + path;
}

QString SyncEngine::metaKey()
{
    return u"sync/meta"_s;
}

SyncEngine::SyncEngine(Vault *vault, WebDavClient *client, LocalStore *store, const QString &device, QObject *parent)
    : QObject(parent)
    , m_vault(vault)
    , m_client(client)
    , m_store(store)
    , m_device(device)
{
    // A dependency destroyed during a run takes its pending callbacks with it (the client's
    // requests above all): end the run instead of waiting for them forever.
    for (QObject *dependency : std::initializer_list<QObject *>{vault, client, store}) {
        if (dependency)
            connect(dependency, &QObject::destroyed, this, &SyncEngine::dependencyDestroyed);
    }
    if (vault)
        connect(vault, &Vault::changed, this, &SyncEngine::onVaultChanged);
}

void SyncEngine::onVaultChanged(const QList<VaultChange> &changes)
{
    if (!m_store)
        return;
    for (const VaultChange &change : changes) {
        if (change.type == ChangeType::Deleted) {
            m_store->remove(renamedKey(change.path));
            continue;
        }
        if (change.type != ChangeType::Renamed)
            continue;
        // A chain (A -> B -> C) is recorded from its start; renamed back, nothing is left.
        const QJsonValue earlier = m_store->get(renamedKey(change.oldPath));
        m_store->remove(renamedKey(change.oldPath));
        // The sync's own renames follow the server; a rename the vault guessed from content (a
        // rescan) proves no more than the content itself, which the run compares anyway.
        if (change.source == ChangeSource::Sync || change.source == ChangeSource::External)
            continue;
        const VaultPath origin = earlier.isObject() ? earlier.toObject().value(u"from"_s).toString() : change.oldPath;
        if (origin.isEmpty() || origin == change.path || !isSyncablePath(change.path)
            || !m_store->contains(stateKey(origin))) {
            continue; // never synced: the run sees a new file anyway
        }
        m_store->set(renamedKey(change.path), QJsonObject{{u"from"_s, origin}});
    }
}

void SyncEngine::dependencyDestroyed()
{
    if (!m_run)
        return;
    // Posted: the dependency's destructor is still running.
    detail::post(this, [weak = std::weak_ptr<SyncRun>(m_run)] {
        if (const std::shared_ptr<SyncRun> run = weak.lock())
            run->dependencyLost();
    });
}

SyncEngine::~SyncEngine()
{
    if (m_run)
        m_run->abandon();
}

Vault *SyncEngine::vault() const
{
    return m_vault;
}

WebDavClient *SyncEngine::client() const
{
    return m_client;
}

LocalStore *SyncEngine::store() const
{
    return m_store;
}

void SyncEngine::setClock(std::function<QDateTime()> clock)
{
    m_clock = std::move(clock);
}

QDateTime SyncEngine::now() const
{
    return m_clock ? m_clock() : QDateTime::currentDateTime();
}

void SyncEngine::setConcurrency(int count)
{
    m_concurrency = std::max(1, count);
}

void SyncEngine::setMaxFileSize(qint64 bytes)
{
    m_maxFileSize = std::max<qint64>(0, bytes);
}

void SyncEngine::setStreamAbove(qint64 bytes)
{
    m_streamAbove = std::max<qint64>(0, bytes);
}

void SyncEngine::setMaxBaseSize(qint64 bytes)
{
    m_maxBaseSize = std::max<qint64>(0, bytes);
}

bool SyncEngine::isSyncing() const
{
    return m_run != nullptr;
}

void SyncEngine::setNextRunNumber(int number)
{
    m_nextRunNumber = std::max(1, number);
}

SyncActivity SyncEngine::activity() const
{
    return m_run ? m_run->activity() : SyncActivity();
}

bool SyncEngine::sync(const SyncRunOptions &options, SyncDoneCallback done)
{
    if (done)
        m_waiters.append(std::move(done));
    if (m_run)
        return false;
    const int number = m_nextRunNumber++;
    if (m_client) {
        m_client->setLogTag(u"#%1"_s.arg(number));
        // Once per session (and after an account change): where this device syncs to.
        if (m_loggedIdentity != m_client->identity()) {
            m_loggedIdentity = m_client->identity();
            qCInfo(detail::lcSync).noquote() << u"#%1 account %2 at %3, concurrency %4, device %5"_s.arg(
                    QString::number(number), m_client->username(), m_client->baseUrl(), QString::number(m_concurrency),
                    m_device);
        }
    }
    const std::shared_ptr<SyncRun> run = std::make_shared<SyncRun>(this, options, number);
    m_run = run;
    Q_EMIT started();
    run->start();
    return true;
}

void SyncEngine::cancel()
{
    if (m_run)
        m_run->cancel();
}

void SyncEngine::startSync(const SyncRunOptions &options, SyncDoneCallback done)
{
    sync(options, std::move(done));
}

void SyncEngine::cancelSync()
{
    cancel();
}

void SyncEngine::resetState()
{
    if (!m_store)
        return;
    m_store->removePrefix(stateKey(QString()));
    m_store->removePrefix(baseKey(QString()));
    m_store->removePrefix(folderKey(QString()));
    m_store->removePrefix(renamedKey(QString()));
    m_store->remove(metaKey());
}

std::optional<SyncFileState> SyncEngine::stateOf(const VaultPath &path) const
{
    if (!m_store)
        return std::nullopt;
    return SyncFileState::fromJson(m_store->get(stateKey(paths::normalize(path))).toObject());
}

std::optional<QString> SyncEngine::mergeBaseOf(const VaultPath &path) const
{
    if (!m_store)
        return std::nullopt;
    const QJsonValue base = m_store->get(baseKey(paths::normalize(path)));
    return base.isString() ? std::optional<QString>(base.toString()) : std::nullopt;
}

VaultPath SyncEngine::renamedFrom(const VaultPath &path) const
{
    if (!m_store)
        return {};
    return m_store->get(renamedKey(paths::normalize(path))).toObject().value(u"from"_s).toString();
}

bool SyncEngine::knowsFolder(const VaultPath &path) const
{
    return m_store && m_store->contains(folderKey(paths::normalize(path)));
}

void SyncEngine::runFinished(const SyncReport &report)
{
    m_run.reset();
    const QList<SyncDoneCallback> waiters = std::exchange(m_waiters, {});
    Q_EMIT finished(report);
    for (const SyncDoneCallback &callback : waiters)
        callback(report);
}

} // namespace brulion::sync
