#include "historymodel.h"

#include "contentutil.h"
#include "dates/format.h"
#include "util/paths.h"
#include "vault/history.h"
#include "vault/vault.h"
#include "workspace.h"
#include "workspacegithub.h"

#include "github/reposync.h"

#include <algorithm>
#include <functional>

#include <QPointer>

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

QString HistoryModel::reasonIcon(const QString &reason)
{
    if (reason == u"user")
        return u"pencil"_s;
    if (reason == u"external")
        return u"file-text"_s;
    if (reason == u"sync")
        return u"refresh-cw"_s;
    if (reason == u"import")
        return u"import"_s;
    if (reason == u"restore")
        return u"history"_s;
    if (reason == u"cli")
        return u"terminal"_s;
    if (reason == u"replace")
        return u"search"_s;
    return u"settings"_s;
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
    // The page's versions on GitHub, in time order among this device's.
    if (m_githubPath != m_path)
        fetchGitHub();
    next += m_github;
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

void HistoryModel::fetchGitHub()
{
    m_githubPath = m_path;
    m_github.clear();
    const int ask = ++m_githubAsk;
    shell::Workspace *ws = workspace();
    shell::WorkspaceGitHub *gh = ws ? ws->github() : nullptr;
    github::RepoSync *sync = gh && gh->linked() ? gh->repoSync() : nullptr;
    if (!sync || m_path.isEmpty())
        return;
    const QPointer<HistoryModel> self(this);
    sync->history(m_path, MaxGitHubVersions,
                  [self, ask](const github::GitHubError &error, const QList<github::FileCommit> &commits) {
                      if (!self || ask != self->m_githubAsk || error.isError())
                          return;
                      QList<Version> versions;
                      for (const github::FileCommit &c : commits)
                          versions.append(
                                  Version{u"github:"_s + c.sha, c.when, 0, u"github"_s, c.sha, c.message, c.author});
                      self->m_github = versions;
                      self->refreshNow();
                  });
}

void HistoryModel::fetchText(const QString &commit)
{
    shell::Workspace *ws = workspace();
    shell::WorkspaceGitHub *gh = ws ? ws->github() : nullptr;
    github::RepoSync *sync = gh && gh->linked() ? gh->repoSync() : nullptr;
    if (!sync || m_fetching.contains(commit))
        return;
    m_fetching.insert(commit);
    const QPointer<HistoryModel> self(this);
    sync->versionAt(m_path, commit, [self, commit](const github::GitHubError &error, const QByteArray &bytes) {
        if (!self)
            return;
        self->m_fetching.remove(commit);
        if (error.isError())
            return;
        self->m_texts.insert(commit, QString::fromUtf8(bytes));
        ++self->m_textSerial;
        Q_EMIT self->textsChanged();
    });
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
        return humanTime(v.time.toMSecsSinceEpoch(), effectiveToday(m_today, workspace()), uiLocale(m_locale));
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
        return dates::formatDateShort(d, uiLocale(m_locale), today.year());
    }
    case SizeRole: return v.size;
    case SizeLabelRole:
        return v.commit.isEmpty() ? humanSize(v.size, uiLocale(m_locale))
                                  : (v.author.isEmpty() ? QString() : v.author + u" · "_s) + v.commit.left(7);
    case ReasonRole: return v.reason;
    case ReasonLabelRole:
        return v.commit.isEmpty() ? reasonLabel(v.reason) : tr("In the repository: %1").arg(v.message);
    case ReasonIconRole: return v.commit.isEmpty() ? reasonIcon(v.reason) : u"git-commit"_s;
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
    if (v.commit.isEmpty())
        return workspace()->historyText(v.id);
    // (Asked for once; textSerial says when it came.)
    if (!m_texts.contains(v.commit))
        const_cast<HistoryModel *>(this)->fetchText(v.commit);
    return m_texts.value(v.commit);
}

bool HistoryModel::restore(int row)
{
    if (row < 0 || row >= m_rows.size() || !workspace())
        return false;
    const Version &v = m_rows.at(row);
    // (A GitHub version: its text, once fetched, written as the page — this text kept as a version.)
    if (!v.commit.isEmpty() && !m_texts.contains(v.commit))
        return false;
    const bool ok = v.commit.isEmpty() ? workspace()->restoreVersion(m_path, v.id)
                                       : workspace()->writeFile(m_path, m_texts.value(v.commit));
    refreshNow();
    return ok;
}

int HistoryModel::rowOf(const QString &id) const
{
    return rowIndex(m_rows, std::ranges::find(m_rows, id, &Version::id));
}

} // namespace brulion::content
