// A Forgejo or Gitea server (Codeberg, a server of one's own) as a RepoHost: its REST API (/api/v1)
// for a notebook kept in a repository there — the branch's head, trees, blobs, the contents API, a
// file's commits — and commits through ChangeFiles (POST …/contents: the files of one commit, each
// with the blob it came from, so a file changed there meanwhile is refused). It writes no trees of
// its own (writesTrees() false): RepoSync commits through commitFiles() and makes no proposals.
// Part of the github module — see github/github.h for the overview.
#pragma once

#include "github/client.h"
#include "log/redact.h"

#include <QHash>
#include <QUrl>

namespace brulion::github {

class ForgejoClient : public RepoHost {
    Q_OBJECT
public:
    /// `base`: the server ("https://codeberg.org"); `transport` is not owned and must outlive it.
    ForgejoClient(sync::HttpTransport *transport, const QUrl &base, QObject *parent = nullptr);
    ~ForgejoClient() override;
    Q_DISABLE_COPY_MOVE(ForgejoClient)

    /// An access token ("" none: public repositories, read only). Masked in every log line.
    void setToken(const QString &token);
    QUrl base() const { return m_base; }

    bool hasToken() const override { return !m_token.isEmpty(); }
    void cancel() override;
    bool writesTrees() const override { return false; }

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

    // Not there (writesTrees() false; proposals refused before): answered with Validation.
    void createBlob(const RepoId &repo, const QByteArray &content, Done<QString> done) override;
    void createTree(const RepoId &repo, const QString &baseTree, const QList<NewTreeEntry> &entries,
                    Done<QString> done) override;
    void createCommit(const RepoId &repo, const QString &message, const QString &tree, const QStringList &parents,
                      Done<QString> done) override;
    void updateBranch(const RepoId &repo, const QString &branch, const QString &sha, Finished done) override;
    void createBranch(const RepoId &repo, const QString &branch, const QString &sha, Finished done) override;
    void createFork(const RepoId &repo, Done<Repository> done) override;
    void createPullRequest(const RepoId &repo, const QString &title, const QString &body, const QString &head,
                           const QString &base, Done<PullRequest> done) override;
    void pullRequest(const RepoId &repo, int number, Done<PullRequest> done) override;

private:
    using Json = std::function<void(const GitHubError &, const QJsonDocument &)>;
    void api(const QByteArray &method, const QString &path, const QJsonDocument &body, Json done);
    QString repoPath(const RepoId &repo) const;
    template<typename T>
    void unsupported(const Done<T> &done);
    void writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                    const QString &message, Done<FileCommitResult> done);

    sync::HttpTransport *m_transport;
    QUrl m_base;
    QString m_token;
    logging::ScopedSecret m_secret;
    int m_nextCall = 0;
    QHash<int, std::function<void(const sync::HttpResponse &)>> m_open;
};

} // namespace brulion::github
