#include "github/gitlab.h"

#include "github/gitobjects.h"

#include <QJsonArray>
#include <QJsonObject>
#include <QPointer>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::github {

namespace {

constexpr int kPageSize = 100;
/// Pages of a tree's listing at most (100 000 entries): more is a folder too large to list.
constexpr int kMaxPages = 1000;

QString encoded(const QString &value)
{
    return QString::fromLatin1(QUrl::toPercentEncoding(value));
}

GitHubError parseError(const QString &what)
{
    return GitHubError::make(GitHubError::Code::Parse, what);
}

TreeEntry entryOf(const QJsonObject &o, const QString &prefix)
{
    const QString path = o.value(u"path"_s).toString();
    return TreeEntry{path.startsWith(prefix) ? path.mid(prefix.size()) : path, o.value(u"mode"_s).toString(),
                     o.value(u"type"_s).toString(), o.value(u"id"_s).toString()};
}

FileCommit commitOf(const QJsonObject &o)
{
    return FileCommit{o.value(u"id"_s).toString(), o.value(u"title"_s).toString().left(300),
                      o.value(u"author_name"_s).toString().left(200),
                      QDateTime::fromString(o.value(u"authored_date"_s).toString(), Qt::ISODate).toUTC()};
}

/// One action of a commit.
QJsonObject actionOf(const FileChange &c)
{
    QJsonObject a{{u"file_path"_s, c.path}};
    a.insert(u"action"_s, c.removed ? u"delete"_s : c.base.isEmpty() ? u"create"_s : u"update"_s);
    if (!c.removed) {
        a.insert(u"encoding"_s, u"base64"_s);
        a.insert(u"content"_s, QString::fromLatin1(c.bytes.toBase64()));
    }
    return a;
}

} // namespace

GitLabClient::GitLabClient(sync::HttpTransport *transport, const QUrl &base, QObject *parent)
    : RestHost(transport, base, parent)
{
    setName(u"GitLab"_s);
}

QString GitLabClient::projectPath(const RepoId &repo) const
{
    return u"projects/"_s + encoded(repo.owner + u'/' + repo.name);
}

User GitLabClient::userOf(const QJsonObject &object) const
{
    return User{object.value(u"username"_s).toString(), object.value(u"name"_s).toString(), {}};
}

QString GitLabClient::branchPath(const RepoId &repo, const QString &name) const
{
    return projectPath(repo) + u"/repository/branches/"_s + encoded(name);
}

QString GitLabClient::branchListPath(const RepoId &repo, const QString &prefix) const
{
    return projectPath(repo) + u"/repository/branches?per_page=100&search=^"_s + encoded(prefix);
}

void GitLabClient::treeOfCommit(const RepoId &, const QString &commit, Done<QString> done)
{
    // (A commit stands for its root tree: tree() lists it by the commit.)
    done({}, commit);
}

void GitLabClient::repository(const RepoId &repo, Done<Repository> done)
{
    api("GET", projectPath(repo), {}, [done](const GitHubError &error, const QJsonDocument &doc) {
        const QJsonObject o = doc.object();
        Repository r;
        const QString path = o.value(u"path_with_namespace"_s).toString();
        r.id = RepoId{path.section(u'/', 0, -2), path.section(u'/', -1)};
        r.defaultBranch = o.value(u"default_branch"_s).toString();
        r.isPrivate = o.value(u"visibility"_s).toString() != u"public"_s;
        r.isFork = o.value(u"forked_from_project"_s).isObject();
        r.archived = o.value(u"archived"_s).toBool();
        r.empty = o.value(u"empty_repo"_s).toBool();
        const QJsonObject permissions = o.value(u"permissions"_s).toObject();
        r.permissionsKnown = !permissions.isEmpty();
        // (Developer, 30, or more — through the project or its group.)
        const int level = std::max(permissions.value(u"project_access"_s).toObject().value(u"access_level"_s).toInt(),
                                   permissions.value(u"group_access"_s).toObject().value(u"access_level"_s).toInt());
        r.canPush = level >= 30;
        r.htmlUrl = QUrl(o.value(u"web_url"_s).toString());
        done(error.isError() || !path.isEmpty() ? error : parseError(u"No project in the answer"_s), r);
    });
}

QString GitLabClient::treePath(const RepoId &repo, const Place &place, bool recursive, int page) const
{
    return projectPath(repo) + u"/repository/tree?ref="_s + encoded(place.ref)
           + (place.path.isEmpty() ? QString() : QString(u"&path="_s + encoded(place.path)))
           + (recursive ? u"&recursive=true"_s : QString()) + u"&per_page="_s + QString::number(kPageSize)
           + u"&page="_s + QString::number(page);
}

void GitLabClient::listTree(const RepoId &repo, const Place &place, bool recursive, int page, QList<TreeEntry> got,
                            Done<QList<TreeEntry>> done)
{
    QPointer<GitLabClient> self(this);
    request("GET", treePath(repo, place, recursive, page), {},
            [self, repo, place, recursive, page, got = std::move(got), done](const GitHubError &error,
                                                                            const sync::HttpResponse &response) mutable {
                if (!self)
                    return;
                const QJsonDocument doc = QJsonDocument::fromJson(response.body);
                if (error.isError() || !doc.isArray()) {
                    done(error.isError() ? error : parseError(u"No tree in the answer"_s), {});
                    return;
                }
                const QString prefix = place.path.isEmpty() ? QString() : QString(place.path + u'/');
                for (const QJsonValue v : doc.array())
                    got.append(entryOf(v.toObject(), prefix));
                const int next = response.headers.value("x-next-page").toInt();
                if (next <= page) {
                    done({}, got);
                    return;
                }
                if (next > kMaxPages) {
                    done(GitHubError::make(GitHubError::Code::TooLarge, u"The folder has too many files to list"_s), {});
                    return;
                }
                self->listTree(repo, place, recursive, next, std::move(got), done);
            });
}

void GitLabClient::tree(const RepoId &repo, const QString &sha, bool recursive, Done<Tree> done)
{
    // A folder listed before, else a commit (its root).
    const Place place = m_places.value(sha, Place{sha, QString()});
    listTree(repo, place, recursive, 1, {}, [sha, done](const GitHubError &error, const QList<TreeEntry> &entries) {
        done(error, error.isError() ? Tree{} : Tree{sha, entries, false});
    });
}

void GitLabClient::folder(const RepoId &repo, const QString &path, const QString &ref, Done<QList<TreeEntry>> done)
{
    QPointer<GitLabClient> self(this);
    listTree(repo, Place{ref, path}, false, 1, {},
             [self, path, ref, done](const GitHubError &error, const QList<TreeEntry> &entries) {
                 if (self) {
                     for (const TreeEntry &e : entries) {
                         if (e.type == u"tree"_s)
                             self->m_places.insert(e.sha, Place{ref, path.isEmpty() ? e.path : path + u'/' + e.path});
                     }
                 }
                 done(error, entries);
             });
}

void GitLabClient::blob(const RepoId &repo, const QString &sha, Done<QByteArray> done)
{
    bytes(projectPath(repo) + u"/repository/blobs/"_s + encoded(sha) + u"/raw"_s,
          [sha, done](const GitHubError &error, const QByteArray &content) { verifiedBlob(sha, error, content, done); });
}

void GitLabClient::rawFile(const RepoId &repo, const QString &commit, const QString &path, Done<QByteArray> done)
{
    bytes(projectPath(repo) + u"/repository/files/"_s + encoded(path) + u"/raw?ref="_s + encoded(commit), std::move(done));
}

QString GitLabClient::commitsPath(const RepoId &repo, const QString &ref, const QString &path, int count) const
{
    return projectPath(repo) + u"/repository/commits?ref_name="_s + encoded(ref) + u"&path="_s + encoded(path)
           + u"&per_page="_s + QString::number(count);
}

QList<FileCommit> GitLabClient::fileCommitsIn(const QJsonArray &list, int count) const
{
    return detail::fileCommitsOf(list, count, commitOf);
}

void GitLabClient::putFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                           const QByteArray &content, Done<QString> done)
{
    if (!branch.isEmpty()) {
        createFile(repo, path, branch, message, content, done);
        return;
    }
    QPointer<GitLabClient> self(this);
    repository(repo, [self, repo, path, message, content, done](const GitHubError &error, const Repository &r) {
        if (!self)
            return;
        if (error.isError()) {
            done(error, {});
            return;
        }
        self->createFile(repo, path, r.defaultBranch.isEmpty() ? u"main"_s : r.defaultBranch, message, content, done);
    });
}

void GitLabClient::createFile(const RepoId &repo, const QString &path, const QString &branch, const QString &message,
                              const QByteArray &content, Done<QString> done)
{
    const QJsonObject body{{u"branch"_s, branch},
                           {u"commit_message"_s, message},
                           {u"encoding"_s, u"base64"_s},
                           {u"content"_s, QString::fromLatin1(content.toBase64())}};
    // (The answer names no commit: the caller reads the branch's head after it.)
    api("POST", projectPath(repo) + u"/repository/files/"_s + encoded(path), QJsonDocument(body),
        [done](const GitHubError &error, const QJsonDocument &) { done(error, QString()); });
}

void GitLabClient::writeFiles(const RepoId &repo, const QString &branch, const QList<FileChange> &changes,
                              const QString &message, Done<FileCommitResult> done)
{
    QJsonArray actions;
    for (const FileChange &c : changes)
        actions.append(actionOf(c));
    const QJsonObject body{{u"branch"_s, branch}, {u"commit_message"_s, message}, {u"actions"_s, actions}};
    api("POST", projectPath(repo) + u"/repository/commits"_s, QJsonDocument(body),
        [done](const GitHubError &error, const QJsonDocument &doc) {
            const QString commit = doc.object().value(u"id"_s).toString();
            done(error.isError() || isSha(commit) ? error : parseError(u"No commit in the answer"_s),
                 FileCommitResult{commit, commit});
        });
}

} // namespace brulion::github
