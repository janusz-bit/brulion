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

    void user(Done<User> done) override;
    void repository(const RepoId &repo, Done<Repository> done) override;
    /// No ETags there: the head is always given (`notModified` false).
    void branch(const RepoId &repo, const QString &name, const QString &etag,
                std::function<void(const GitHubError &, const BranchHead &, bool notModified)> done) override;
    void branchNames(const RepoId &repo, const QString &prefix, Done<QStringList> done) override;
    void tree(const RepoId &repo, const QString &sha, bool recursive, Done<Tree> done) override;
    void folder(const RepoId &repo, const QString &path, const QString &ref, Done<QList<TreeEntry>> done) override;
    void blob(const RepoId &repo, const QString &sha, Done<QByteArray> done) override;
    void rawFile(const RepoId &repo, const QString &commit, const QString &path, Done<QByteArray> done) override;
    void commits(const RepoId &repo, const QString &ref, const QString &path, int limit,
                 Done<QList<FileCommit>> done) override;
    void putFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                 const QByteArray &content, Done<QString> done) override;
    /// The branch's head checked first (NotFastForward when it is no longer `parent`), then one
    /// ChangeFiles; the new commit and its tree.
    void commitFiles(const RepoId &repo, const QString &branch, const QString &parent, const QList<FileChange> &changes,
                     const QString &message, Done<FileCommitResult> done) override;


protected:
    QString apiPrefix() const override { return QStringLiteral("api/v1/"); }
    std::pair<QByteArray, QByteArray> authorization(const QString &token) const override
    {
        return {"Authorization", "token " + token.toUtf8()};
    }

private:
    QString repoPath(const RepoId &repo) const;
    void writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                    const QString &message, Done<FileCommitResult> done);
};

} // namespace brulion::github
