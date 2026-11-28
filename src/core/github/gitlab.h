// A GitLab server (gitlab.com, a server of one's own) as a RepoHost: its REST API (/api/v4) for a
// notebook kept in a project there — the branch's head, the repository's tree listed by commit and
// path (page by page), raw blobs and files, a file's commits — and commits of actions (POST
// …/repository/commits: the files of one commit, after the branch's head is checked). GitLab
// names no commit's tree: a commit stands for its root tree (the folder trees listed are Git's
// own ids), and a listing gives no sizes. It writes no trees of its own (writesTrees() false):
// RepoSync commits through commitFiles() and makes no proposals there. Part of the github module —
// see github/github.h for the overview.
#pragma once

#include "github/resthost.h"

#include <QHash>

namespace brulion::github {

class GitLabClient : public RestHost {
    Q_OBJECT
public:
    GitLabClient(sync::HttpTransport *transport, const QUrl &base, QObject *parent = nullptr);

    void repository(const RepoId &repo, Done<Repository> done) override;
    /// `sha`: a commit (its root) or a folder's tree listed before by folder().
    void tree(const RepoId &repo, const QString &sha, bool recursive, Done<Tree> done) override;
    void folder(const RepoId &repo, const QString &path, const QString &ref, Done<QList<TreeEntry>> done) override;
    void blob(const RepoId &repo, const QString &sha, Done<QByteArray> done) override;
    void rawFile(const RepoId &repo, const QString &commit, const QString &path, Done<QByteArray> done) override;
    /// A new file (an empty project's first commit); `branch` "" the project's default ("main" when
    /// it has none yet).
    void putFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                 const QByteArray &content, Done<QString> done) override;

protected:
    QString apiPrefix() const override { return QStringLiteral("api/v4/"); }
    std::pair<QByteArray, QByteArray> authorization(const QString &token) const override
    {
        return {"PRIVATE-TOKEN", token.toUtf8()};
    }

    User userOf(const QJsonObject &object) const override;
    QString branchPath(const RepoId &repo, const QString &name) const override;
    QString branchListPath(const RepoId &repo, const QString &prefix) const override;
    QString commitsPath(const RepoId &repo, const QString &ref, const QString &path, int count) const override;
    QList<FileCommit> fileCommitsIn(const QJsonArray &list, int count) const override;
    void treeOfCommit(const RepoId &repo, const QString &commit, Done<QString> done) override;
    /// One commit of actions (POST …/repository/commits); its tree: the commit.
    void writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                    const QString &message, Done<FileCommitResult> done) override;

private:
    struct Place {
        QString ref;
        QString path;
    };
    QString projectPath(const RepoId &repo) const;
    /// Every entry of the listing of `path` at `ref` (from page `page` on, after `got`).
    void listTree(const RepoId &repo, const Place &place, bool recursive, int page, QList<TreeEntry> got,
                  Done<QList<TreeEntry>> done);
    QString treePath(const RepoId &repo, const Place &place, bool recursive, int page) const;
    void createFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                    const QByteArray &content, Done<QString> done);
    /// Folder trees listed (their id → where): what tree() of such an id lists.
    QHash<QString, Place> m_places;
};

} // namespace brulion::github
