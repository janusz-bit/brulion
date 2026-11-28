#include "github/resthost.h"

#include "github/gitobjects.h"
#include "log/categories.h"

#include <QJsonArray>
#include <QJsonObject>

#include <QPointer>
#include <QTimer>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::github {

RestHost::RestHost(sync::HttpTransport *transport, const QUrl &base, QObject *parent)
    : RepoHost(parent), m_transport(transport), m_base(base)
{ }

RestHost::~RestHost() = default;

void RestHost::setToken(const QString &token)
{
    m_token = token.trimmed();
    m_secret.reset(m_token);
}

void RestHost::cancel()
{
    detail::cancelAll(this, std::exchange(m_open, {}));
}

QUrl RestHost::urlOf(const QString &path) const
{
    QUrl url = m_base;
    const QString root = m_base.path().endsWith(u'/') ? m_base.path() : QString(m_base.path() + u'/');
    url.setPath(root + apiPrefix() + path.section(u'?', 0, 0), QUrl::TolerantMode);
    if (path.contains(u'?'))
        url.setQuery(path.section(u'?', 1), QUrl::TolerantMode);
    return url;
}

void RestHost::request(const QByteArray &method, const QString &path, const QJsonDocument &body, Raw done)
{
    sync::HttpRequest r;
    r.method = method;
    const QUrl url = urlOf(path);
    r.url = url;
    r.body = body.isNull() ? QByteArray() : body.toJson(QJsonDocument::Compact);
    r.timeoutMs = 60000;
    r.headers.emplaceBack("Accept", "application/json");
    if (!r.body.isEmpty())
        r.headers.emplaceBack("Content-Type", "application/json");
    // (Only to the server given: the transport follows no redirect elsewhere.)
    if (!m_token.isEmpty())
        r.headers.append(authorization(m_token));
    const int call = ++m_nextCall;
    m_open.insert(call, [done](const sync::HttpResponse &response) {
        const bool ok = response.status >= 200 && response.status < 300;
        done(ok ? GitHubError() : GitHubClient::errorOf(response), response);
    });
    qCDebug(logging::lcNet).noquote() << u"%1 %2 %3"_s.arg(m_name, QString::fromLatin1(method),
                                                           url.toString(QUrl::RemoveUserInfo | QUrl::RemoveQuery));
    QPointer<RestHost> self(this);
    m_transport->send(r, [self, call](const sync::HttpResponse &response) {
        if (!self)
            return;
        if (const auto handler = self->m_open.take(call))
            handler(response);
    });
}

void RestHost::api(const QByteArray &method, const QString &path, const QJsonDocument &body, Json done)
{
    request(method, path, body, [done](const GitHubError &error, const sync::HttpResponse &response) {
        done(error, error.isError() ? QJsonDocument() : QJsonDocument::fromJson(response.body));
    });
}

void RestHost::unsupported(const Finished &done)
{
    QTimer::singleShot(0, this, [done, host = m_name] {
        done(GitHubError::make(GitHubError::Code::Validation, u"Not on a %1 server"_s.arg(host)));
    });
}

void RestHost::bytes(const QString &path, Done<QByteArray> done)
{
    request("GET", path, {}, [done](const GitHubError &error, const sync::HttpResponse &response) {
        done(error, error.isError() ? QByteArray() : response.body);
    });
}

void RestHost::user(Done<User> done)
{
    QPointer<RestHost> self(this);
    api("GET", u"user"_s, {}, [self, done](const GitHubError &error, const QJsonDocument &doc) {
        const User u = self ? self->userOf(doc.object()) : User{};
        done(error.isError() || !u.login.isEmpty()
                     ? error
                     : GitHubError::make(GitHubError::Code::Parse, u"No user in the answer"_s),
             u);
    });
}

void RestHost::branch(const RepoId &repo, const QString &name, const QString &,
                      std::function<void(const GitHubError &, const BranchHead &, bool)> done)
{
    QPointer<RestHost> self(this);
    api("GET", branchPath(repo, name), {},
        [self, repo, name, done](const GitHubError &error, const QJsonDocument &doc) {
            if (!self)
                return;
            if (error.code == GitHubError::Code::NotFound)
                self->emptyOrMissing(repo, error, done);
            else if (error.isError())
                done(error, {}, false);
            else
                self->headOf(repo, name, doc.object(), done);
        });
}

void RestHost::headOf(const RepoId &repo, const QString &name, const QJsonObject &branch,
                      std::function<void(const GitHubError &, const BranchHead &, bool)> done)
{
    const QString commit = branch.value(u"commit"_s).toObject().value(u"id"_s).toString();
    if (!isSha(commit)) {
        done(GitHubError::make(GitHubError::Code::Parse, u"No commit in the answer"_s), {}, false);
        return;
    }
    treeOfCommit(repo, commit, [name, commit, done](const GitHubError &error, const QString &tree) {
        done(error, error.isError() ? BranchHead{} : BranchHead{name, commit, tree, QString()}, false);
    });
}

void RestHost::emptyOrMissing(const RepoId &repo, const GitHubError &missing,
                              std::function<void(const GitHubError &, const BranchHead &, bool)> done)
{
    // (No branch at all: a repository made without a first commit — as GitHub's 409.)
    repository(repo, [missing, done](const GitHubError &error, const Repository &r) {
        done(!error.isError() && r.empty
                     ? GitHubError::make(GitHubError::Code::EmptyRepository, u"The repository is empty"_s, 409)
                     : missing,
             {}, false);
    });
}

void RestHost::branchNames(const RepoId &repo, const QString &prefix, Done<QStringList> done)
{
    api("GET", branchListPath(repo, prefix), {}, [prefix, done](const GitHubError &error, const QJsonDocument &doc) {
        QStringList names;
        for (const QJsonValue v : doc.array()) {
            const QString name = v.toObject().value(u"name"_s).toString();
            if (!name.isEmpty() && name.startsWith(prefix))
                names.append(name);
        }
        done(error, names);
    });
}

void RestHost::commits(const RepoId &repo, const QString &ref, const QString &path, int limit,
                       Done<QList<FileCommit>> done)
{
    const int count = std::clamp(limit, 1, 100);
    QPointer<RestHost> self(this);
    api("GET", commitsPath(repo, ref, path, count), {},
        [self, count, done](const GitHubError &error, const QJsonDocument &doc) {
            using C = GitHubError::Code;
            if (error.code == C::Conflict || error.code == C::EmptyRepository || error.code == C::NotFound) {
                done({}, {}); // no commit yet (Forgejo: 409, GitLab: 404)
                return;
            }
            done(error, self && !error.isError() ? self->fileCommitsIn(doc.array(), count) : QList<FileCommit>{});
        });
}

void RestHost::verifiedBlob(const QString &sha, const GitHubError &error, const QByteArray &bytes,
                            const Done<QByteArray> &done)
{
    const GitHubError e = error.isError() ? error : detail::verifiedBlob(sha, bytes);
    done(e, e.isError() ? QByteArray() : bytes);
}

void RestHost::commitFiles(const RepoId &repo, const QString &branch, const QString &parent,
                           const QList<FileChange> &changes, const QString &message, Done<FileCommitResult> done)
{
    // The head first: a branch that moved on is pulled again (RepoSync) before anything is written.
    QPointer<RestHost> self(this);
    this->branch(repo, branch, {},
                 [self, repo, branch, parent, changes, message, done](const GitHubError &error, const BranchHead &head,
                                                                      bool) {
                     if (!self)
                         return;
                     if (error.isError() || head.commit != parent) {
                         done(error.isError() ? error
                                              : GitHubError::make(GitHubError::Code::NotFastForward,
                                                                  u"The branch moved on"_s, 409),
                              {});
                         return;
                     }
                     self->writeFiles(repo, branch, changes, message,
                                      [done](const GitHubError &written, const FileCommitResult &made) {
                                          // (A file changed there meanwhile: as a branch that moved on.)
                                          GitHubError e = written;
                                          if (e.code == GitHubError::Code::Validation
                                              || e.code == GitHubError::Code::Conflict)
                                              e.code = GitHubError::Code::NotFastForward;
                                          done(e, made);
                                      });
                 });
}

void RestHost::createBlob(const RepoId &, const QByteArray &, Done<QString> done)
{
    unsupported(done);
}

void RestHost::createTree(const RepoId &, const QString &, const QList<NewTreeEntry> &, Done<QString> done)
{
    unsupported(done);
}

void RestHost::createCommit(const RepoId &, const QString &, const QString &, const QStringList &, Done<QString> done)
{
    unsupported(done);
}

void RestHost::updateBranch(const RepoId &, const QString &, const QString &, Finished done)
{
    unsupported(done);
}

void RestHost::createBranch(const RepoId &, const QString &, const QString &, Finished done)
{
    unsupported(done);
}

void RestHost::createFork(const RepoId &, Done<Repository> done)
{
    unsupported(done);
}

void RestHost::createPullRequest(const RepoId &, const QString &, const QString &, const QString &, const QString &,
                                 Done<PullRequest> done)
{
    unsupported(done);
}

void RestHost::pullRequest(const RepoId &, int, Done<PullRequest> done)
{
    unsupported(done);
}

} // namespace brulion::github
