// WorkspaceComments — a page's comments in a shared notebook (QML: `Workspace.comments`; docs/UI.md
// "Comments", docs/SYNTAX.md "Comments"): over core comments::CommentStore, one file each under
// .brulion/comments, synced with the notebook. Written under this device's author name (`author`,
// AppSettings "comments/author"; none: the system's user name), listed as threads, answered,
// resolved by anyone, one's own removed; a page's rename takes its comments along; `changed()`
// when a comment came, went or changed (here or through the sync).
//
// threads(path): [{ id, author, when ("today 10:12"), text, block, resolved, mine,
//                   replies: [{ id, author, when, text, mine }] }], oldest first.
#pragma once

#include <QDateTime>
#include <QMetaObject>
#include <QObject>
#include <QPointer>
#include <QVariantList>

#include <functional>
#include <memory>

namespace brulion {
class Vault;
struct VaultChange;
namespace comments {
class CommentStore;
struct Comment;
} // namespace comments
} // namespace brulion

namespace brulion::shell {

class WorkspaceComments : public QObject {
    Q_OBJECT
    Q_PROPERTY(QString author READ author WRITE setAuthor NOTIFY authorChanged FINAL)

public:
    explicit WorkspaceComments(QObject *parent = nullptr);
    ~WorkspaceComments() override;

    void attach(Vault *vault);
    void detach();
    void setSettingsAccess(std::function<QVariant(const QString &, const QVariant &)> get,
                           std::function<void(const QString &, const QVariant &)> set);
    void setClock(std::function<QDateTime()> clock) { m_clock = std::move(clock); }
    void setLanguage(const QString &language) { m_language = language; }

    QString author() const;
    void setAuthor(const QString &author);

    Q_INVOKABLE QVariantList threads(const QString &path) const;
    Q_INVOKABLE int count(const QString &path) const;
    /// Threads not resolved yet.
    Q_INVOKABLE int openCount(const QString &path) const;
    /// A new comment on `path` (its block `block`, "" the page; `replyTo` a thread's comment).
    Q_INVOKABLE bool add(const QString &path, const QString &text, const QString &block, const QString &replyTo);
    Q_INVOKABLE bool setResolved(const QString &id, bool resolved);
    /// One's own only (its author is this device's name).
    Q_INVOKABLE bool remove(const QString &id);

Q_SIGNALS:
    void changed();
    void authorChanged();

private:
    void onVaultChanged(const QList<VaultChange> &changes);
    /// A renamed page's comments moved along: true when there were some.
    bool followPage(const VaultChange &change);
    QVariantMap rowOf(const comments::Comment &c) const;

    QPointer<Vault> m_vault;
    std::unique_ptr<comments::CommentStore> m_store;
    QMetaObject::Connection m_connection;
    std::function<QVariant(const QString &, const QVariant &)> m_get;
    std::function<void(const QString &, const QVariant &)> m_set;
    std::function<QDateTime()> m_clock;
    QString m_language = QStringLiteral("en");
};

} // namespace brulion::shell
