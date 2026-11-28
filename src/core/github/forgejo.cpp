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
    : RestHost(transport, base, parent)
{
    setName(u"Forgejo"_s);
}

QString ForgejoClient::repoPath(const RepoId &repo) const
{
    return u"repos/"_s + encodePath(repo.owner) + u'/' + encodePath(repo.name);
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
    request("GET", repoPath(repo) + u"/raw/"_s + encodePath(path) + u"?ref="_s + queryValue(commit), {},
            [done](const GitHubError &error, const sync::HttpResponse &response) {
                done(error, error.isError() ? QByteArray() : response.body);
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

} // namespace brulion::github
