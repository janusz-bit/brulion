// RestHost — a Git host that writes no trees of its own, reached through its REST API (Forgejo,
// GitLab): the requests to the server given (its API's prefix, its token's header), cancel(), what
// every such host does alike — the user, a branch's head (an empty repository told apart from a
// missing branch), branch names, a commit of files after the head is checked — and the calls such a
// host does not have (trees, blobs, commits, refs, forks, pull requests: RepoSync commits through
// commitFiles() and makes no proposals there). Each host gives its paths and JSON. Part of the
// github module.
#pragma once

#include "github/client.h"
#include "log/redact.h"

#include <QHash>
#include <QJsonDocument>
#include <QUrl>

namespace brulion::github {

class RestHost : public RepoHost {
    Q_OBJECT
public:
    /// `base`: the server ("https://codeberg.org"); `transport` is not owned and must outlive it.
    RestHost(sync::HttpTransport *transport, const QUrl &base, QObject *parent = nullptr);
    ~RestHost() override;
    Q_DISABLE_COPY_MOVE(RestHost)

    /// An access token ("" none: public repositories, read only). Masked in every log line.
    void setToken(const QString &token) override;
    QUrl base() const { return m_base; }

    bool hasToken() const override { return !m_token.isEmpty(); }
    void cancel() override;
    bool writesTrees() const override { return false; }

    void user(Done<User> done) override;
    /// No ETags there: the head is always given (`notModified` false). A missing branch of a
    /// repository with no commit yet is EmptyRepository.
    void branch(const RepoId &repo, const QString &name, const QString &etag,
                std::function<void(const GitHubError &, const BranchHead &, bool notModified)> done) override;
    void branchNames(const RepoId &repo, const QString &prefix, Done<QStringList> done) override;
    /// None (no error) in a repository with no commit yet.
    void commits(const RepoId &repo, const QString &ref, const QString &path, int limit,
                 Done<QList<FileCommit>> done) override;
    /// The branch's head checked first (NotFastForward when it is no longer `parent`), then
    /// writeFiles(); a file changed there meanwhile is NotFastForward too.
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

protected:
    using Json = std::function<void(const GitHubError &, const QJsonDocument &)>;
    using Raw = std::function<void(const GitHubError &, const sync::HttpResponse &)>;
    /// The API's path after the server ("api/v1/", "api/v4/") and the token's header.
    virtual QString apiPrefix() const = 0;
    virtual std::pair<QByteArray, QByteArray> authorization(const QString &token) const = 0;
    /// `method` of `path` (after the prefix; its query after "?"): its JSON, or its error.
    void api(const QByteArray &method, const QString &path, const QJsonDocument &body, Json done);
    /// … its whole answer (raw files; headers of pages).
    void request(const QByteArray &method, const QString &path, const QJsonDocument &body, Raw done);
    /// The whole body of `path` (raw files and blobs).
    void bytes(const QString &path, Done<QByteArray> done);
    /// `bytes` to `done` when they are blob `sha` (else Integrity), or `error`.
    static void verifiedBlob(const QString &sha, const GitHubError &error, const QByteArray &bytes,
                             const Done<QByteArray> &done);
    QString name() const { return m_name; }
    void setName(const QString &name) { m_name = name; }

    // What each host gives (paths after the API's prefix).
    virtual User userOf(const QJsonObject &object) const = 0;
    virtual QString branchPath(const RepoId &repo, const QString &name) const = 0;
    virtual QString branchListPath(const RepoId &repo, const QString &prefix) const = 0;
    /// The newest `count` commits of `ref` touching `path`, and their JSON read.
    virtual QString commitsPath(const RepoId &repo, const QString &ref, const QString &path, int count) const = 0;
    virtual QList<FileCommit> fileCommitsIn(const QJsonArray &list, int count) const = 0;
    /// The tree of `commit` (GitLab names none: the commit itself).
    virtual void treeOfCommit(const RepoId &repo, const QString &commit, Done<QString> done) = 0;
    /// One commit of `changes` on `branch` (its head checked before): the commit and its tree.
    virtual void writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                            const QString &message, Done<FileCommitResult> done) = 0;

private:
    QUrl urlOf(const QString &path) const;
    template<typename T>
    void unsupported(const Done<T> &done)
    {
        unsupported(Finished([done](const GitHubError &error) { done(error, T{}); }));
    }
    void unsupported(const Finished &done);
    void headOf(const RepoId &repo, const QString &name, const QJsonObject &branch,
                std::function<void(const GitHubError &, const BranchHead &, bool)> done);
    void emptyOrMissing(const RepoId &repo, const GitHubError &missing,
                        std::function<void(const GitHubError &, const BranchHead &, bool)> done);

    sync::HttpTransport *m_transport;
    QUrl m_base;
    QString m_token;
    QString m_name = QStringLiteral("REST");
    logging::ScopedSecret m_secret;
    int m_nextCall = 0;
    QHash<int, std::function<void(const sync::HttpResponse &)>> m_open;
};

} // namespace brulion::github
