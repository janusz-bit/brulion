// RestHost — a Git host that writes no trees of its own, reached through its REST API (Forgejo,
// GitLab): the requests to the server given (its API's prefix, its token's header), cancel(), and
// the calls such a host does not have (trees, blobs, commits, refs, forks, pull requests: RepoSync
// commits through commitFiles() and makes no proposals there). Part of the github module.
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
    void setToken(const QString &token);
    QUrl base() const { return m_base; }

    bool hasToken() const override { return !m_token.isEmpty(); }
    void cancel() override;
    bool writesTrees() const override { return false; }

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
    QString name() const { return m_name; }
    void setName(const QString &name) { m_name = name; }

private:
    template<typename T>
    void unsupported(const Done<T> &done);
    void unsupported(const Finished &done);

    sync::HttpTransport *m_transport;
    QUrl m_base;
    QString m_token;
    QString m_name = QStringLiteral("REST");
    logging::ScopedSecret m_secret;
    int m_nextCall = 0;
    QHash<int, std::function<void(const sync::HttpResponse &)>> m_open;
};

} // namespace brulion::github
