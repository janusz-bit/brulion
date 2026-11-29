// WorkspaceGit — the open notebook as a Git work tree, synced through the git program (QML:
// `Workspace.git`; docs/UI.md "Notebooks in a Git repository"): a desktop's notebook folder that
// is in a work tree (a clone of one's own repository, on any server git reaches) shows its branch
// and its changes, and Sync commits them, gets what the remote has (a fast-forward, or this
// device's commits rebased over the remote's; a conflict stops it with the rebase undone) and
// pushes. Over core gitcli::Client; none where git does not run (Android, the browser).
//
// QML values: checked (the folder was asked once), available (a work tree), branch, changeCount,
// ahead / behind (the upstream; 0 without one), hasUpstream, busy, statusText (one translated
// line), lastMessage / lastOk (the last Sync's). Sync answers syncFinished(ok, message).
#pragma once

#include <QObject>
#include <QString>

#include <functional>

namespace brulion {
class Vault;
}

namespace brulion::gitcli {
class Client;
}

namespace brulion::shell {

class WorkspaceGit : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool checked READ checked NOTIFY changed FINAL)
    Q_PROPERTY(bool available READ available NOTIFY changed FINAL)
    Q_PROPERTY(QString branch READ branch NOTIFY changed FINAL)
    Q_PROPERTY(int changeCount READ changeCount NOTIFY changed FINAL)
    Q_PROPERTY(int ahead READ ahead NOTIFY changed FINAL)
    Q_PROPERTY(int behind READ behind NOTIFY changed FINAL)
    Q_PROPERTY(bool hasUpstream READ hasUpstream NOTIFY changed FINAL)
    Q_PROPERTY(bool busy READ busy NOTIFY changed FINAL)
    Q_PROPERTY(QString statusText READ statusText NOTIFY changed FINAL)
    Q_PROPERTY(QString lastMessage READ lastMessage NOTIFY changed FINAL)
    Q_PROPERTY(bool lastOk READ lastOk NOTIFY changed FINAL)

public:
    explicit WorkspaceGit(QObject *parent = nullptr);
    ~WorkspaceGit() override;

    void attach(Vault *vault);
    void detach();

    bool checked() const { return m_checked; }
    bool available() const { return m_available; }
    QString branch() const { return m_branch; }
    int changeCount() const { return m_changes; }
    int ahead() const { return m_ahead; }
    int behind() const { return m_behind; }
    bool hasUpstream() const { return m_hasUpstream; }
    bool busy() const { return m_busy; }
    QString statusText() const;
    QString lastMessage() const { return m_lastMessage; }
    bool lastOk() const { return m_lastOk; }

    /// The work tree's state read again (status: branch, changes, ahead / behind).
    Q_INVOKABLE void refresh();
    /// Commit every change (`message`, "" a default), pull, push: syncFinished(ok, message).
    Q_INVOKABLE void sync(const QString &message);
    /// The message of a commit of `count` notes made by Sync.
    Q_INVOKABLE QString defaultMessage(int count) const;

Q_SIGNALS:
    void changed();
    void syncFinished(bool ok, const QString &message);

private:
    gitcli::Client *git();
    void readStatus(std::function<void()> then = {});
    // Sync's steps, in order.
    void commitStep(const QString &message);
    void remoteStep();
    void pullStep();
    void rebaseStep();
    void pushStep();
    void finish(bool ok, const QString &message);

    QString m_folder;
    gitcli::Client *m_git = nullptr;
    int m_generation = 0; ///< a new notebook: older answers are dropped
    bool m_checked = false;
    bool m_available = false;
    QString m_branch;
    int m_changes = 0;
    int m_ahead = 0;
    int m_behind = 0;
    bool m_hasUpstream = false;
    bool m_busy = false;
    QString m_lastMessage;
    bool m_lastOk = true;
};

} // namespace brulion::shell
