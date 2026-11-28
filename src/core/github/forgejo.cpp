#include "github/forgejo.h"

#include "github/address.h"
#include "github/gitobjects.h"
#include "log/categories.h"

#include <QJsonArray>
#include <QJsonObject>
#include <QPointer>
#include <QTimer>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::github {

namespace {

constexpr int kCancelledStatus = -1;

QString queryValue(const QString &value)
{
    return QString::fromLatin1(QUrl::toPercentEncoding(value));
}

QJsonObject object(const QJsonDocument &doc)
{
    return doc.object();
}

GitHubError parseError(const QString &what)
{
    return GitHubError::make(GitHubError::Code::Parse, what);
}

} // namespace

ForgejoClient::ForgejoClient(sync::HttpTransport *transport, const QUrl &base, QObject *parent)
    : RepoHost(parent), m_transport(transport), m_base(base)
{
}

ForgejoClient::~ForgejoClient() = default;

void ForgejoClient::setToken(const QString &token)
{
    m_token = token.trimmed();
    m_secret.reset(m_token);
}

void ForgejoClient::cancel()
{
    const auto open = std::exchange(m_open, {});
    for (const auto &handler : open) {
        QMetaObject::invokeMethod(
                this,
                [handler] {
                    sync::HttpResponse response;
                    response.status = kCancelledStatus;
                    response.networkError = u"Cancelled"_s;
                    handler(response);
                },
                Qt::QueuedConnection);
    }
}

QString ForgejoClient::repoPath(const RepoId &repo) const
{
    return u"repos/"_s + encodePath(repo.owner) + u'/' + encodePath(repo.name);
}

void ForgejoClient::api(const QByteArray &method, const QString &path, const QJsonDocument &body, Json done)
{
    sync::HttpRequest request;
    request.method = method;
    QUrl url = m_base;
    const QString query = path.contains(u'?') ? path.section(u'?', 1) : QString();
    url.setPath(m_base.path().chopped(m_base.path().endsWith(u'/') ? 1 : 0) + u"/api/v1/"_s + path.section(u'?', 0, 0),
                QUrl::TolerantMode);
    if (!query.isEmpty())
        url.setQuery(query, QUrl::TolerantMode);
    request.url = url;
    request.body = body.isNull() ? QByteArray() : body.toJson(QJsonDocument::Compact);
    request.timeoutMs = 60000;
    request.headers.emplaceBack("Accept", "application/json");
    if (!request.body.isEmpty())
        request.headers.emplaceBack("Content-Type", "application/json");
    // (Only to the server given: the transport follows no redirect elsewhere.)
    if (!m_token.isEmpty())
        request.headers.emplaceBack("Authorization", "token " + m_token.toUtf8());
    const int call = ++m_nextCall;
    m_open.insert(call, [done](const sync::HttpResponse &response) {
        const GitHubError error = response.status >= 200 && response.status < 300 ? GitHubError()
                                                                                    : GitHubClient::errorOf(response);
        done(error, error.isError() ? QJsonDocument() : QJsonDocument::fromJson(response.body));
    });
    qCDebug(logging::lcNet).noquote() << u"Forgejo %1 %2"_s.arg(QString::fromLatin1(method),
                                                                url.toString(QUrl::RemoveUserInfo | QUrl::RemoveQuery));
    QPointer<ForgejoClient> self(this);
    m_transport->send(request, [self, call](const sync::HttpResponse &response) {
        if (!self)
            return;
        if (const auto handler = self->m_open.take(call))
            handler(response);
    });
}

void ForgejoClient::user(Done<User> done)
{
    api("GET", u"user"_s, {}, [done](const GitHubError &error, const QJsonDocument &doc) {
        User u;
        u.login = object(doc).value(u"login"_s).toString();
        u.name = object(doc).value(u"full_name"_s).toString();
        done(error.isError() || !u.login.isEmpty() ? error : parseError(u"No user in the answer"_s), u);
    });
}

void ForgejoClient::repository(const RepoId &repo, Done<Repository> done)
{
    api("GET", repoPath(repo), {}, [done](const GitHubError &error, const QJsonDocument &doc) {
        done(error, error.isError() ? Repository{} : detail::repositoryOf(object(doc)));
    });
}

void ForgejoClient::branch(const RepoId &repo, const QString &name, const QString &,
                           std::function<void(const GitHubError &, const BranchHead &, bool)> done)
{
    QPointer<ForgejoClient> self(this);
    api("GET", repoPath(repo) + u"/branches/"_s + encodePath(name), {},
        [self, repo, name, done](const GitHubError &error, const QJsonDocument &doc) {
            const QString commit = object(doc).value(u"commit"_s).toObject().value(u"id"_s).toString();
            if (error.isError() || !isSha(commit) || !self) {
                done(error.isError() ? error : parseError(u"No commit in the answer"_s), {}, false);
                return;
            }
            // (Its tree: the commit's.)
            self->api("GET", self->repoPath(repo) + u"/git/commits/"_s + commit, {},
                      [name, commit, done](const GitHubError &commitError, const QJsonDocument &c) {
                          const QString tree = object(c).value(u"commit"_s).toObject().value(u"tree"_s).toObject().value(
                                  u"sha"_s).toString();
                          if (commitError.isError() || !isSha(tree)) {
                              done(commitError.isError() ? commitError : parseError(u"No tree in the answer"_s), {},
                                   false);
                              return;
                          }
                          done({}, BranchHead{name, commit, tree, QString()}, false);
                      });
        });
}

void ForgejoClient::branchNames(const RepoId &repo, const QString &prefix, Done<QStringList> done)
{
    api("GET", repoPath(repo) + u"/branches?limit=100"_s, {}, [prefix, done](const GitHubError &error,
                                                                            const QJsonDocument &doc) {
        QStringList names;
        for (const QJsonValue v : doc.array()) {
            const QString name = v.toObject().value(u"name"_s).toString();
            if (!name.isEmpty() && name.startsWith(prefix))
                names.append(name);
        }
        done(error, names);
    });
}

void ForgejoClient::tree(const RepoId &repo, const QString &sha, bool recursive, Done<Tree> done)
{
    api("GET",
        repoPath(repo) + u"/git/trees/"_s + encodePath(sha) + (recursive ? u"?recursive=true&per_page=100000"_s : QString()),
        {}, [done](const GitHubError &error, const QJsonDocument &doc) {
            done(error, error.isError() ? Tree{} : detail::treeOf(object(doc)));
        });
}

void ForgejoClient::folder(const RepoId &repo, const QString &path, const QString &ref, Done<QList<TreeEntry>> done)
{
    const QString where = path.isEmpty() ? QString() : QString(u'/' + encodePath(path));
    api("GET", repoPath(repo) + u"/contents"_s + where + u"?ref="_s + queryValue(ref), {},
        [done](const GitHubError &error, const QJsonDocument &doc) {
            if (error.isError() || !doc.isArray()) {
                done(error.isError() ? error
                                     : GitHubError::make(GitHubError::Code::NotFound, u"Not a folder"_s, 404),
                     {});
                return;
            }
            QList<TreeEntry> entries;
            for (const QJsonValue v : doc.array()) {
                const QJsonObject o = v.toObject();
                const QString type = o.value(u"type"_s).toString();
                entries.append(TreeEntry{o.value(u"name"_s).toString(), QString(),
                                         type == u"dir"_s ? u"tree"_s : type == u"submodule"_s ? u"commit"_s : u"blob"_s,
                                         o.value(u"sha"_s).toString(), o.value(u"size"_s).toInteger(-1)});
            }
            done({}, entries);
        });
}

void ForgejoClient::blob(const RepoId &repo, const QString &sha, Done<QByteArray> done)
{
    api("GET", repoPath(repo) + u"/git/blobs/"_s + encodePath(sha), {},
        [sha, done](const GitHubError &error, const QJsonDocument &doc) {
            if (error.isError()) {
                done(error, {});
                return;
            }
            const QByteArray bytes = QByteArray::fromBase64(object(doc).value(u"content"_s).toString().toLatin1());
            // (Only the blob asked for: its bytes must be it.)
            if (blobSha(bytes) != sha) {
                done(GitHubError::make(GitHubError::Code::Integrity, u"The server sent another blob"_s), {});
                return;
            }
            done({}, bytes);
        });
}

void ForgejoClient::rawFile(const RepoId &repo, const QString &commit, const QString &path, Done<QByteArray> done)
{
    // (The contents API's base64 through the folder's listing would take two requests: the raw file.)
    sync::HttpRequest request;
    request.method = "GET";
    QUrl url = m_base;
    url.setPath(m_base.path().chopped(m_base.path().endsWith(u'/') ? 1 : 0) + u"/api/v1/"_s + repoPath(repo)
                        + u"/raw/"_s + encodePath(path),
                QUrl::TolerantMode);
    url.setQuery(u"ref="_s + queryValue(commit), QUrl::TolerantMode);
    request.url = url;
    request.timeoutMs = 60000;
    if (!m_token.isEmpty())
        request.headers.emplaceBack("Authorization", "token " + m_token.toUtf8());
    QPointer<ForgejoClient> self(this);
    m_transport->send(request, [self, done](const sync::HttpResponse &response) {
        if (!self)
            return;
        const bool ok = response.status >= 200 && response.status < 300;
        done(ok ? GitHubError() : GitHubClient::errorOf(response), ok ? response.body : QByteArray());
    });
}

void ForgejoClient::commits(const RepoId &repo, const QString &ref, const QString &path, int limit,
                            Done<QList<FileCommit>> done)
{
    const int count = std::clamp(limit, 1, 100);
    api("GET",
        repoPath(repo) + u"/commits?sha="_s + queryValue(ref) + u"&path="_s + queryValue(path) + u"&limit="_s
                + QString::number(count) + u"&stat=false"_s,
        {}, [count, done](const GitHubError &error, const QJsonDocument &doc) {
            if (error.code == GitHubError::Code::Conflict || error.code == GitHubError::Code::EmptyRepository) {
                done({}, {});
                return;
            }
            QList<FileCommit> list;
            for (const QJsonValue v : doc.array()) {
                const QJsonObject o = v.toObject();
                const QJsonObject c = o.value(u"commit"_s).toObject();
                const QJsonObject author = c.value(u"author"_s).toObject();
                FileCommit fc{o.value(u"sha"_s).toString(), c.value(u"message"_s).toString().section(u'\n', 0, 0).left(300),
                              author.value(u"name"_s).toString().left(200),
                              QDateTime::fromString(author.value(u"date"_s).toString(), Qt::ISODate).toUTC()};
                if (isSha(fc.sha))
                    list.append(fc);
                if (list.size() >= count)
                    break;
            }
            done(error, list);
        });
}

void ForgejoClient::putFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                            const QByteArray &content, Done<QString> done)
{
    const QJsonObject body{{u"branch"_s, branch},
                           {u"message"_s, message},
                           {u"content"_s, QString::fromLatin1(content.toBase64())}};
    api("POST", repoPath(repo) + u"/contents/"_s + encodePath(path), QJsonDocument(body),
        [done](const GitHubError &error, const QJsonDocument &doc) {
            const QString sha = object(doc).value(u"commit"_s).toObject().value(u"sha"_s).toString();
            done(error.isError() || isSha(sha) ? error : parseError(u"No commit in the answer"_s), sha);
        });
}

void ForgejoClient::commitFiles(const RepoId &repo, const QString &branch, const QString &parent,
                                const QList<FileChange> &changes, const QString &message, Done<FileCommitResult> done)
{
    // The head first: a branch that moved on is pulled again (RepoSync) before anything is written.
    QPointer<ForgejoClient> self(this);
    this->branch(repo, branch, {}, [self, repo, branch, parent, changes, message, done](
                                           const GitHubError &error, const BranchHead &head, bool) {
        if (!self)
            return;
        if (error.isError() || head.commit != parent) {
            done(error.isError() ? error
                                 : GitHubError::make(GitHubError::Code::NotFastForward, u"The branch moved on"_s, 409),
                 {});
            return;
        }
        self->writeFiles(repo, branch, changes, message, done);
    });
}

void ForgejoClient::writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                               const QString &message, Done<FileCommitResult> done)
{
    QJsonArray files;
    for (const FileChange &c : changes) {
        QJsonObject f{{u"path"_s, c.path}};
        f.insert(u"operation"_s, c.removed ? u"delete"_s : c.base.isEmpty() ? u"create"_s : u"update"_s);
        if (!c.removed)
            f.insert(u"content"_s, QString::fromLatin1(c.bytes.toBase64()));
        // (The blob this device's version came from: a file changed there meanwhile is refused.)
        if (!c.base.isEmpty())
            f.insert(u"sha"_s, c.base);
        files.append(f);
    }
    const QJsonObject body{{u"branch"_s, branch}, {u"message"_s, message}, {u"files"_s, files}};
    QPointer<ForgejoClient> self(this);
    api("POST", repoPath(repo) + u"/contents"_s, QJsonDocument(body),
        [self, repo, done](const GitHubError &error, const QJsonDocument &doc) {
            const QString commit = object(doc).value(u"commit"_s).toObject().value(u"sha"_s).toString();
            if (error.isError() || !isSha(commit) || !self) {
                // (A file changed there meanwhile: as a branch that moved on.)
                GitHubError e = error.isError() ? error : parseError(u"No commit in the answer"_s);
                if (e.code == GitHubError::Code::Validation || e.code == GitHubError::Code::Conflict)
                    e.code = GitHubError::Code::NotFastForward;
                done(e, {});
                return;
            }
            self->api("GET", self->repoPath(repo) + u"/git/commits/"_s + commit, {},
                      [commit, done](const GitHubError &commitError, const QJsonDocument &c) {
                          const QString tree = object(c).value(u"commit"_s).toObject().value(u"tree"_s).toObject().value(
                                  u"sha"_s).toString();
                          done(commitError.isError() || isSha(tree) ? commitError
                                                                    : parseError(u"No tree in the answer"_s),
                               FileCommitResult{commit, tree});
                      });
        });
}

template<typename T>
void ForgejoClient::unsupported(const Done<T> &done)
{
    QTimer::singleShot(0, this, [done] {
        done(GitHubError::make(GitHubError::Code::Validation, u"Not on a Forgejo server"_s), T{});
    });
}

void ForgejoClient::createBlob(const RepoId &, const QByteArray &, Done<QString> done)
{
    unsupported(done);
}

void ForgejoClient::createTree(const RepoId &, const QString &, const QList<NewTreeEntry> &, Done<QString> done)
{
    unsupported(done);
}

void ForgejoClient::createCommit(const RepoId &, const QString &, const QString &, const QStringList &,
                                 Done<QString> done)
{
    unsupported(done);
}

void ForgejoClient::updateBranch(const RepoId &, const QString &, const QString &, Finished done)
{
    QTimer::singleShot(0, this, [done] { done(GitHubError::make(GitHubError::Code::Validation, u"Not on a Forgejo server"_s)); });
}

void ForgejoClient::createBranch(const RepoId &, const QString &, const QString &, Finished done)
{
    QTimer::singleShot(0, this, [done] { done(GitHubError::make(GitHubError::Code::Validation, u"Not on a Forgejo server"_s)); });
}

void ForgejoClient::createFork(const RepoId &, Done<Repository> done)
{
    unsupported(done);
}

void ForgejoClient::createPullRequest(const RepoId &, const QString &, const QString &, const QString &,
                                      const QString &, Done<PullRequest> done)
{
    unsupported(done);
}

void ForgejoClient::pullRequest(const RepoId &, int, Done<PullRequest> done)
{
    unsupported(done);
}

} // namespace brulion::github
