#include "historymodel.h"
#include "dates/languages.h"

#include "contentutil.h"
#include "dates/format.h"
#include "util/paths.h"
#include "vault/history.h"
#include "vault/vault.h"
#include "workspace.h"
#include "workspacegithub.h"
#include "workspacesync.h"

#include "github/reposync.h"
#include "sync/webdavclient.h"

#include <algorithm>
#include <functional>

#include <QPointer>
#include <QTimeZone>

namespace brulion::content {

using namespace Qt::StringLiterals;

HistoryModel::HistoryModel(QObject *parent) : WorkspaceListModel(parent) { }

void HistoryModel::setPath(const QString &path)
{
    const QString p = paths::normalize(path);
    if (m_path == p)
        return;
    m_path = p;
    Q_EMIT pathChanged();
    scheduleRefresh(0);
}

void HistoryModel::setLocale(const QString &locale)
{
    if (m_locale == locale)
        return;
    m_locale = locale;
    Q_EMIT localeChanged();
    if (!m_rows.isEmpty())
        Q_EMIT dataChanged(index(0), index(int(m_rows.size()) - 1));
}

void HistoryModel::setToday(const QString &today)
{
    if (m_today == today)
        return;
    m_today = today;
    Q_EMIT todayChanged();
    if (!m_rows.isEmpty())
        Q_EMIT dataChanged(index(0), index(int(m_rows.size()) - 1));
}

QString HistoryModel::reasonLabel(const QString &reason)
{
    if (reason == u"user")
        return tr("Replaced by your edit");
    if (reason == u"external")
        return tr("Replaced by another program");
    if (reason == u"sync")
        return tr("Replaced by sync");
    if (reason == u"import")
        return tr("Replaced by an import");
    if (reason == u"restore")
        return tr("Replaced by a restored version");
    if (reason == u"cli")
        return tr("Replaced from the command line (agent)"); // brulion-cli, e.g. an AI agent
    if (reason == u"replace")
        return tr("Replaced by Find and replace in the notebook");
    return tr("Replaced by Brulion");
}

QString HistoryModel::labelOf(const Version &v)
{
    if (v.reason == u"github")
        return tr("In the repository: %1").arg(v.message);
    if (v.reason == u"server")
        return v.author.isEmpty() ? tr("On the server") : tr("On the server, by %1").arg(v.author);
    return reasonLabel(v.reason);
}

QString HistoryModel::reasonIcon(const QString &reason)
{
    static const QHash<QString, QString> icons{
            {u"user"_s, u"pencil"_s},    {u"external"_s, u"file-text"_s}, {u"sync"_s, u"refresh-cw"_s},
            {u"import"_s, u"import"_s},  {u"restore"_s, u"history"_s},    {u"cli"_s, u"terminal"_s},
            {u"replace"_s, u"search"_s}, {u"github"_s, u"git-commit"_s},  {u"server"_s, u"cloud"_s},
    };
    return icons.value(reason, u"settings"_s);
}

void HistoryModel::refresh()
{
    QList<Version> next;
    QString current;
    bool exists = false;
    shell::Workspace *ws = workspace();
    History *history = ws && ws->vault() ? ws->vault()->history() : nullptr;
    if (ws && ws->isOpen() && !m_path.isEmpty()) {
        exists = ws->exists(m_path);
        current = exists ? ws->readFile(m_path) : QString();
        if (history) {
            const QList<HistoryEntry> entries = history->list(m_path);
            next.reserve(entries.size());
            for (const HistoryEntry &e : entries)
                next.append(Version{e.id, e.time, e.size, e.reason, {}, {}, {}});
        }
    }
    // The page's versions on GitHub and the server, in time order among this device's.
    if (m_remotePath != m_path)
        fetchRemote();
    next += m_github;
    next += m_server;
    std::ranges::stable_sort(next, std::greater<>(), &Version::time);
    applyRows(m_rows, next, [](const Version &v) { return v.id; }, std::equal_to<>{});
    // "newest" moves with new versions.
    if (!m_rows.isEmpty())
        Q_EMIT dataChanged(index(0), index(std::min<int>(1, int(m_rows.size()) - 1)), { NewestRole });
    if (current != m_current || exists != m_exists) {
        m_current = current;
        m_exists = exists;
        Q_EMIT currentChanged();
    }
}

void HistoryModel::fetchRemote()
{
    m_remotePath = m_path;
    m_github.clear();
    m_server.clear();
    const int ask = ++m_remoteAsk;
    if (m_path.isEmpty())
        return;
    fetchGitHub(ask);
    fetchServer(ask);
}

void HistoryModel::fetchGitHub(int ask)
{
    shell::Workspace *ws = workspace();
    shell::WorkspaceGitHub *gh = ws ? ws->github() : nullptr;
    github::RepoSync *sync = gh && gh->linked() ? gh->repoSync() : nullptr;
    if (!sync)
        return;
    const QPointer<HistoryModel> self(this);
    sync->history(m_path, MaxGitHubVersions,
                  [self, ask](const github::GitHubError &error, const QList<github::FileCommit> &commits) {
                      if (!self || ask != self->m_remoteAsk || error.isError())
                          return;
                      QList<Version> versions;
                      for (const github::FileCommit &c : commits)
                          versions.append(
                                  Version{u"github:"_s + c.sha, c.when, 0, u"github"_s, c.sha, c.message, c.author});
                      self->m_github = versions;
                      self->refreshNow();
                  });
}

void HistoryModel::fetchServer(int ask)
{
    shell::Workspace *ws = workspace();
    shell::WorkspaceSync *sync = ws ? ws->sync() : nullptr;
    if (!sync)
        return;
    const QPointer<HistoryModel> self(this);
    sync->serverVersions(m_path, [self, ask](const QList<sync::FileVersion> &list) {
        if (!self || ask != self->m_remoteAsk || list.isEmpty())
            return;
        QList<Version> versions;
        for (const sync::FileVersion &v : list)
            versions.append(Version{u"server:"_s + v.id,
                                    QDateTime::fromMSecsSinceEpoch(v.mtime, QTimeZone::UTC),
                                    v.size,
                                    u"server"_s,
                                    v.id,
                                    {},
                                    v.author});
        self->m_server = versions;
        self->refreshNow();
    });
}

void HistoryModel::fetchText(const Version &version)
{
    shell::Workspace *ws = workspace();
    if (!ws || m_fetching.contains(version.id))
        return;
    const QPointer<HistoryModel> self(this);
    const auto take = [self, id = version.id](bool ok, const QByteArray &bytes) {
        if (!self)
            return;
        self->m_fetching.remove(id);
        if (!ok)
            return;
        self->m_texts.insert(id, QString::fromUtf8(bytes));
        ++self->m_textSerial;
        Q_EMIT self->textsChanged();
    };
    m_fetching.insert(version.id);
    if (!fetchFrom(ws, version, take))
        m_fetching.remove(version.id);
}

bool HistoryModel::fetchFrom(shell::Workspace *ws, const Version &version,
                             const std::function<void(bool, const QByteArray &)> &take) const
{
    if (version.reason == u"server") {
        if (ws->sync())
            ws->sync()->serverVersionText(m_path, version.remote, take);
        return ws->sync() != nullptr;
    }
    shell::WorkspaceGitHub *gh = ws->github();
    github::RepoSync *sync = gh && gh->linked() ? gh->repoSync() : nullptr;
    if (sync) {
        sync->versionAt(m_path, version.remote, [take](const github::GitHubError &error, const QByteArray &bytes) {
            take(!error.isError(), bytes);
        });
    }
    return sync != nullptr;
}

QVariant HistoryModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= m_rows.size())
        return {};
    const Version &v = m_rows.at(index.row());
    const QDateTime local = v.time.toLocalTime();
    switch (role) {
    case IdRole: return v.id;
    case TimeRole: return local.isValid() ? local.toString(u"yyyy-MM-ddTHH:mm:ss"_s) : QString();
    case WhenRole:
        if (!local.isValid())
            return QString();
        return humanTime(v.time.toMSecsSinceEpoch(), effectiveToday(m_today, workspace()), dates::uiLocaleOr(m_locale));
    case ClockRole: return local.isValid() ? local.toString(u"HH:mm"_s) : QString();
    case DayRole: {
        if (!local.isValid())
            return QString();
        const QDate d = local.date();
        const QDate today = effectiveToday(m_today, workspace());
        if (d == today)
            return tr("Today");
        if (d == today.addDays(-1))
            return tr("Yesterday");
        return dates::formatDateShort(d, dates::uiLocaleOr(m_locale), today.year());
    }
    case SizeRole: return v.size;
    case SizeLabelRole:
        if (v.reason == u"github")
            return QString((v.author.isEmpty() ? QString() : v.author + u" · "_s) + v.remote.left(7));
        return humanSize(v.size, dates::uiLocaleOr(m_locale));
    case ReasonRole: return v.reason;
    case ReasonLabelRole: return labelOf(v);
    case ReasonIconRole: return reasonIcon(v.reason);
    case NewestRole: return index.row() == 0;
    }
    return {};
}

QHash<int, QByteArray> HistoryModel::roleNames() const
{
    static const QHash<int, QByteArray> names{{IdRole, "id"},
                                              {TimeRole, "time"},
                                              {WhenRole, "when"},
                                              {ClockRole, "clock"},
                                              {DayRole, "day"},
                                              {SizeRole, "size"},
                                              {SizeLabelRole, "sizeLabel"},
                                              {ReasonRole, "reason"},
                                              {ReasonLabelRole, "reasonLabel"},
                                              {ReasonIconRole, "reasonIcon"},
                                              {NewestRole, "newest"}};
    return names;
}

QVariantMap HistoryModel::get(int row) const
{
    QVariantMap out;
    if (row < 0 || row >= m_rows.size())
        return out;
    const QHash<int, QByteArray> names = roleNames();
    for (const auto &[role, name] : names.asKeyValueRange())
        out.insert(QString::fromLatin1(name), data(index(row), role));
    return out;
}

QString HistoryModel::textAt(int row) const
{
    if (row < 0 || row >= m_rows.size() || !workspace())
        return {};
    const Version &v = m_rows.at(row);
    if (v.remote.isEmpty())
        return workspace()->historyText(v.id);
    // (Asked for once; textSerial says when it came.)
    if (!m_texts.contains(v.id))
        const_cast<HistoryModel *>(this)->fetchText(v);
    return m_texts.value(v.id);
}

bool HistoryModel::restore(int row)
{
    if (row < 0 || row >= m_rows.size() || !workspace())
        return false;
    const Version &v = m_rows.at(row);
    // (A version elsewhere: its text, once fetched, written as the page — this text kept as a version.)
    if (!v.remote.isEmpty() && !m_texts.contains(v.id))
        return false;
    const bool ok = v.remote.isEmpty() ? workspace()->restoreVersion(m_path, v.id)
                                       : workspace()->writeFile(m_path, m_texts.value(v.id));
    refreshNow();
    return ok;
}

int HistoryModel::rowOf(const QString &id) const
{
    return rowIndex(m_rows, std::ranges::find(m_rows, id, &Version::id));
}

} // namespace brulion::content
