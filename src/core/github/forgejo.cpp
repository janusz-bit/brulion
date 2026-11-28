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

/// One file of a ChangeFiles.
QJsonObject changeOf(const FileChange &c)
{
    QJsonObject f{{u"path"_s, c.path}};
    f.insert(u"operation"_s, c.removed ? u"delete"_s : c.base.isEmpty() ? u"create"_s : u"update"_s);
    if (!c.removed)
        f.insert(u"content"_s, QString::fromLatin1(c.bytes.toBase64()));
    // (The blob this device's version came from: a file changed there meanwhile is refused.)
    if (!c.base.isEmpty())
        f.insert(u"sha"_s, c.base);
    return f;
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

User ForgejoClient::userOf(const QJsonObject &object) const
{
    return User{object.value(u"login"_s).toString(), object.value(u"full_name"_s).toString(), {}};
}

QString ForgejoClient::branchPath(const RepoId &repo, const QString &name) const
{
    return repoPath(repo) + u"/branches/"_s + encodePath(name);
}

QString ForgejoClient::branchListPath(const RepoId &repo, const QString &) const
{
    return repoPath(repo) + u"/branches?limit=100"_s;
}

void ForgejoClient::treeOfCommit(const RepoId &repo, const QString &commit, Done<QString> done)
{
    api("GET", repoPath(repo) + u"/git/commits/"_s + commit, {},
        [done](const GitHubError &error, const QJsonDocument &c) {
            const QString tree =
                    object(c).value(u"commit"_s).toObject().value(u"tree"_s).toObject().value(u"sha"_s).toString();
            done(error.isError() || isSha(tree) ? error : parseError(u"No tree in the answer"_s), tree);
        });
}

void ForgejoClient::repository(const RepoId &repo, Done<Repository> done)
{
    api("GET", repoPath(repo), {}, [done](const GitHubError &error, const QJsonDocument &doc) {
        done(error, error.isError() ? Repository{} : detail::repositoryOf(object(doc)));
    });
}

void ForgejoClient::tree(const RepoId &repo, const QString &sha, bool recursive, Done<Tree> done)
{
    api("GET",
        repoPath(repo) + u"/git/trees/"_s + encodePath(sha)
                + (recursive ? u"?recursive=true&per_page=100000"_s : QString()),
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
                done(error.isError() ? error : GitHubError::make(GitHubError::Code::NotFound, u"Not a folder"_s, 404),
                     {});
                return;
            }
            QList<TreeEntry> entries;
            for (const QJsonValue v : doc.array()) {
                const QJsonObject o = v.toObject();
                const QString type = o.value(u"type"_s).toString();
                entries.append(TreeEntry{o.value(u"name"_s).toString(), QString(),
                                         type == u"dir"_s         ? u"tree"_s
                                         : type == u"submodule"_s ? u"commit"_s
                                                                  : u"blob"_s,
                                         o.value(u"sha"_s).toString(), o.value(u"size"_s).toInteger(-1)});
            }
            done({}, entries);
        });
}

void ForgejoClient::blob(const RepoId &repo, const QString &sha, Done<QByteArray> done)
{
    api("GET", repoPath(repo) + u"/git/blobs/"_s + encodePath(sha), {},
        [sha, done](const GitHubError &error, const QJsonDocument &doc) {
            verifiedBlob(sha, error, QByteArray::fromBase64(object(doc).value(u"content"_s).toString().toLatin1()),
                         done);
        });
}

void ForgejoClient::rawFile(const RepoId &repo, const QString &commit, const QString &path, Done<QByteArray> done)
{
    bytes(repoPath(repo) + u"/raw/"_s + encodePath(path) + u"?ref="_s + queryValue(commit), std::move(done));
}

QString ForgejoClient::commitsPath(const RepoId &repo, const QString &ref, const QString &path, int count) const
{
    return repoPath(repo) + u"/commits?sha="_s + queryValue(ref) + u"&path="_s + queryValue(path) + u"&limit="_s
           + QString::number(count) + u"&stat=false"_s;
}

QList<FileCommit> ForgejoClient::fileCommitsIn(const QJsonArray &list, int count) const
{
    return detail::fileCommitsOf(list, count, detail::gitHubCommitOf);
}

void ForgejoClient::putFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                            const QByteArray &content, Done<QString> done)
{
    QJsonObject body{{u"message"_s, message}, {u"content"_s, QString::fromLatin1(content.toBase64())}};
    // ("" the default branch: an empty repository's first file makes it.)
    if (!branch.isEmpty())
        body.insert(u"branch"_s, branch);
    api("POST", repoPath(repo) + u"/contents/"_s + encodePath(path), QJsonDocument(body),
        [done](const GitHubError &error, const QJsonDocument &doc) {
            const QString sha = object(doc).value(u"commit"_s).toObject().value(u"sha"_s).toString();
            done(error.isError() || isSha(sha) ? error : parseError(u"No commit in the answer"_s), sha);
        });
}

void ForgejoClient::writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                               const QString &message, Done<FileCommitResult> done)
{
    QJsonArray files;
    for (const FileChange &c : changes)
        files.append(changeOf(c));
    const QJsonObject body{{u"branch"_s, branch}, {u"message"_s, message}, {u"files"_s, files}};
    QPointer<ForgejoClient> self(this);
    api("POST", repoPath(repo) + u"/contents"_s, QJsonDocument(body),
        [self, repo, done](const GitHubError &error, const QJsonDocument &doc) {
            const QString commit = object(doc).value(u"commit"_s).toObject().value(u"sha"_s).toString();
            if (error.isError() || !isSha(commit) || !self) {
                done(error.isError() ? error : parseError(u"No commit in the answer"_s), {});
                return;
            }
            self->treeOfCommit(repo, commit, [commit, done](const GitHubError &treeError, const QString &tree) {
                done(treeError, FileCommitResult{commit, tree});
            });
        });
}

} // namespace brulion::github
