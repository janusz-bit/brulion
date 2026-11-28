// A Forgejo or Gitea server (Codeberg, a server of one's own) as a RepoHost: its REST API (/api/v1)
// for a notebook kept in a repository there — the branch's head, trees, blobs, the contents API, a
// file's commits — and commits through ChangeFiles (POST …/contents: the files of one commit, each
// with the blob it came from, so a file changed there meanwhile is refused). It writes no trees of
// its own (writesTrees() false): RepoSync commits through commitFiles() and makes no proposals.
// Part of the github module — see github/github.h for the overview.
#pragma once

#include "github/resthost.h"

namespace brulion::github {

class ForgejoClient : public RestHost {
    Q_OBJECT
public:
    ForgejoClient(sync::HttpTransport *transport, const QUrl &base, QObject *parent = nullptr);

    void repository(const RepoId &repo, Done<Repository> done) override;
    void tree(const RepoId &repo, const QString &sha, bool recursive, Done<Tree> done) override;
    void folder(const RepoId &repo, const QString &path, const QString &ref, Done<QList<TreeEntry>> done) override;
    void blob(const RepoId &repo, const QString &sha, Done<QByteArray> done) override;
    void rawFile(const RepoId &repo, const QString &commit, const QString &path, Done<QByteArray> done) override;
    void putFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                 const QByteArray &content, Done<QString> done) override;

protected:
    QString apiPrefix() const override { return QStringLiteral("api/v1/"); }
    std::pair<QByteArray, QByteArray> authorization(const QString &token) const override
    {
        return {"Authorization", "token " + token.toUtf8()};
    }

    User userOf(const QJsonObject &object) const override;
    QString branchPath(const RepoId &repo, const QString &name) const override;
    QString branchListPath(const RepoId &repo, const QString &prefix) const override;
    QString commitsPath(const RepoId &repo, const QString &ref, const QString &path, int count) const override;
    QList<FileCommit> fileCommitsIn(const QJsonArray &list, int count) const override;
    void treeOfCommit(const RepoId &repo, const QString &commit, Done<QString> done) override;
    /// One ChangeFiles (POST …/contents), each file with the blob it came from.
    void writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes, const QString &message,
                    Done<FileCommitResult> done) override;

private:
    QString repoPath(const RepoId &repo) const;
};

} // namespace brulion::github
