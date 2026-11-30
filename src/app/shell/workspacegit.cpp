#include "workspacegit.h"

#include "gitcli/client.h"
#include "log/categories.h"
#include "vault/vault.h"

#include <QLoggingCategory>
#include <QPointer>

using namespace Qt::StringLiterals;

namespace brulion::shell {

WorkspaceGit::WorkspaceGit(QObject *parent) : QObject(parent) { }

WorkspaceGit::~WorkspaceGit() = default;

gitcli::Client *WorkspaceGit::git()
{
    if (!m_git)
        m_git = new gitcli::Client(this);
    return m_git;
}

void WorkspaceGit::attach(Vault *vault)
{
    detach();
    m_folder = vault ? vault->rootPath() : QString();
    if (m_folder.isEmpty())
        return;
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    git()->repository(m_folder, [self, generation](const gitcli::RepoInfo &info) {
        if (!self || generation != self->m_generation)
            return;
        if (!info.isRepo || info.bare) {
            self->m_checked = true;
            Q_EMIT self->changed();
            return;
        }
        // (Available once its state is known: never a repository without a branch.)
        self->readStatus([self] {
            if (!self)
                return;
            self->m_checked = true;
            self->m_available = true;
            Q_EMIT self->changed();
        });
    });
}

void WorkspaceGit::detach()
{
    ++m_generation;
    m_folder.clear();
    const bool had = m_checked || m_available;
    m_checked = m_available = m_busy = m_hasUpstream = false;
    m_branch.clear();
    m_changes = m_ahead = m_behind = 0;
    m_lastMessage.clear();
    m_lastOk = true;
    if (had)
        Q_EMIT changed();
}

void WorkspaceGit::refresh()
{
    if (m_available)
        readStatus();
}

void WorkspaceGit::readStatus(std::function<void()> then)
{
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    git()->status(m_folder, [self, generation, then = std::move(then)](const gitcli::StatusReport &report) {
        if (!self || generation != self->m_generation)
            return;
        if (report.ok) {
            const gitcli::BranchStatus &b = report.status.branch;
            self->m_branch = b.head;
            self->m_changes = int(report.changes.size());
            self->m_ahead = b.ahead;
            self->m_behind = b.behind;
            self->m_hasUpstream = !b.upstream.isEmpty();
            Q_EMIT self->changed();
        }
        if (then)
            then();
    });
}

QString WorkspaceGit::defaultMessage(int count) const
{
    return tr("Update %n note(s) from Brulion", "", std::max(1, count));
}

QString WorkspaceGit::statusText() const
{
    if (!m_available)
        return {};
    if (m_busy)
        return tr("Syncing with Git…");
    QStringList parts;
    if (m_changes > 0)
        parts << tr("%n change(s) not committed", "", m_changes);
    if (m_ahead > 0)
        parts << tr("%n commit(s) to push", "", m_ahead);
    if (m_behind > 0)
        parts << tr("%n commit(s) to pull", "", m_behind);
    return parts.isEmpty() ? tr("Up to date on “%1”").arg(m_branch) : parts.join(u" · "_s);
}

void WorkspaceGit::sync(const QString &message)
{
    if (!m_available || m_busy)
        return;
    m_busy = true;
    Q_EMIT changed();
    QPointer<WorkspaceGit> self(this);
    readStatus([self, message] {
        if (self)
            self->commitStep(message);
    });
}

void WorkspaceGit::commitStep(const QString &message)
{
    if (m_changes == 0) {
        remoteStep();
        return;
    }
    const QString text = message.trimmed().isEmpty() ? defaultMessage(m_changes) : message.trimmed();
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    git()->commitAll(m_folder, text, [self, generation](const gitcli::Outcome &outcome) {
        if (!self || generation != self->m_generation)
            return;
        if (!outcome.ok) {
            self->finish(false, outcome.message);
            return;
        }
        self->remoteStep();
    });
}

void WorkspaceGit::remoteStep()
{
    // A repository without a remote: committed, nothing to send.
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    gitcli::RunOptions readOnly;
    readOnly.readOnly = true;
    git()->git(m_folder, {u"remote"_s}, readOnly, [self, generation](const gitcli::RunResult &result) {
        if (!self || generation != self->m_generation)
            return;
        if (!result.ok() || result.out.trimmed().isEmpty()) {
            self->finish(true, tr("Committed. This repository has no remote to send it to."));
            return;
        }
        self->git()->fetch(self->m_folder, [self, generation](const gitcli::Outcome &fetched) {
            if (!self || generation != self->m_generation)
                return;
            if (!fetched.ok) {
                self->finish(false, fetched.message);
                return;
            }
            self->readStatus([self] {
                if (self)
                    self->pullStep();
            });
        });
    });
}

void WorkspaceGit::pullStep()
{
    if (m_behind == 0) {
        pushStep();
        return;
    }
    if (m_ahead > 0) {
        rebaseStep();
        return;
    }
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    git()->pull(m_folder, [self, generation](const gitcli::Outcome &outcome) {
        if (!self || generation != self->m_generation)
            return;
        if (!outcome.ok) {
            self->finish(false, outcome.message);
            return;
        }
        self->readStatus([self] {
            if (self)
                self->pushStep();
        });
    });
}

void WorkspaceGit::rebaseStep()
{
    // Commits on both sides: this device's go on top of the remote's (no merge commits in a
    // notebook's history); a conflict undoes the rebase — the commits stay as they were.
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    git()->git(m_folder, {u"rebase"_s, u"--quiet"_s, u"@{upstream}"_s}, {},
               [self, generation](const gitcli::RunResult &result) {
                   if (!self || generation != self->m_generation)
                       return;
                   if (result.ok()) {
                       self->readStatus([self] {
                           if (self)
                               self->pushStep();
                       });
                       return;
                   }
                   self->git()->git(self->m_folder, {u"rebase"_s, u"--abort"_s}, {},
                                    [self, generation](const gitcli::RunResult &) {
                                        if (!self || generation != self->m_generation)
                                            return;
                                        self->readStatus();
                                        self->finish(false, tr("A note changed on both sides: merge them in a Git "
                                                               "program, then Sync again. Your commit is kept."));
                                    });
               });
}

void WorkspaceGit::pushStep()
{
    if (m_ahead == 0 && m_hasUpstream) {
        finish(true, tr("Up to date."));
        return;
    }
    const int generation = m_generation;
    QPointer<WorkspaceGit> self(this);
    git()->push(m_folder, [self, generation](const gitcli::Outcome &outcome) {
        if (!self || generation != self->m_generation)
            return;
        // (Finished once the state is read again: what was pushed is no longer "to push".)
        self->readStatus([self, outcome] {
            if (self)
                self->finish(outcome.ok, outcome.ok ? tr("Synced with Git.") : outcome.message);
        });
    });
}

void WorkspaceGit::finish(bool ok, const QString &message)
{
    m_busy = false;
    m_lastOk = ok;
    m_lastMessage = message;
    qCInfo(logging::lcSync).noquote() << u"Git: %1 (%2)"_s.arg(ok ? u"synced"_s : u"failed"_s, message);
    Q_EMIT changed();
    Q_EMIT syncFinished(ok, message);
}

} // namespace brulion::shell
#include "moc_workspacegit.cpp"
