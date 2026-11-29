#include "fakegitlab.h"

#include "fakehost.h"
#include "github/gitobjects.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QUrlQuery>

using namespace Qt::StringLiterals;
using brulion::sync::HttpCallback;
using brulion::sync::HttpRequest;
using brulion::sync::HttpResponse;

namespace githubtest {

namespace {

HttpResponse notFound()
{
    return jsonAnswer(404, QJsonObject{{u"message"_s, u"404 Not Found"_s}});
}

QString decoded(const QString &part)
{
    return QUrl::fromPercentEncoding(part.toLatin1());
}

} // namespace

void FakeGitLab::send(const HttpRequest &request, HttpCallback done)
{
    const QString full = request.url.path(QUrl::FullyEncoded);
    const qsizetype at = full.indexOf(u"/api/v4/"_s);
    const QString path = at < 0 ? full : full.mid(at + 8);
    log.append(QString::fromLatin1(request.method) + u' ' + decoded(path));
    token.clear();
    for (const auto &[name, value] : request.headers) {
        if (name == "PRIVATE-TOKEN")
            token = value;
    }
    if (path == u"user"_s) {
        return askGitHub(m_github, "GET", u"user"_s, {}, [done](const HttpResponse &r) {
            if (r.status != 200)
                return done(r);
            done(jsonAnswer(200, QJsonObject{{u"username"_s, objectOf(r).value(u"login"_s)},
                                             {u"name"_s, objectOf(r).value(u"name"_s)}}));
        });
    }
    if (path == u"version"_s) // (wants a token, as on most servers)
        return done(token.isEmpty() ? jsonAnswer(401, QJsonObject{{u"message"_s, u"401 Unauthorized"_s}})
                                    : jsonAnswer(200, QJsonObject{{u"version"_s, u"17.6.0"_s}}));
    const QStringList parts = path.split(u'/');
    if (parts.size() < 2 || parts.at(0) != u"projects"_s)
        return done(notFound());
    project(decoded(parts.at(1)), parts.mid(2).join(u'/'), request, done);
}

void FakeGitLab::project(const QString &repo, const QString &rest, const HttpRequest &request, HttpCallback done)
{
    const QString base = u"repos/"_s + repo;
    const QUrlQuery query(request.url);
    if (rest.isEmpty()) {
        const bool empty = m_github->repo(repo) && m_github->repo(repo)->branches.isEmpty();
        return askGitHub(m_github, "GET", base, {}, [done, empty](const HttpResponse &r) {
            if (r.status != 200)
                return done(r);
            const QJsonObject p = objectOf(r);
            const bool push = p.value(u"permissions"_s).toObject().value(u"push"_s).toBool();
            done(jsonAnswer(
                    200,
                    QJsonObject{{u"path_with_namespace"_s, p.value(u"full_name"_s)},
                                {u"default_branch"_s, p.value(u"default_branch"_s)},
                                {u"visibility"_s, p.value(u"private"_s).toBool() ? u"private"_s : u"public"_s},
                                {u"archived"_s, p.value(u"archived"_s)},
                                {u"empty_repo"_s, empty},
                                {u"web_url"_s, QString(u"https://gitlab.com/"_s + p.value(u"full_name"_s).toString())},
                                {u"permissions"_s, QJsonObject{{u"project_access"_s,
                                                                QJsonObject{{u"access_level"_s, push ? 30 : 10}}}}}}));
        });
    }
    if (rest.startsWith(u"repository/branches/"_s)) {
        const QString branch = decoded(rest.mid(20));
        const QString head = m_github->head(repo, branch);
        if (head.isEmpty())
            return done(notFound());
        return done(jsonAnswer(200, QJsonObject{{u"name"_s, branch}, {u"commit"_s, QJsonObject{{u"id"_s, head}}}}));
    }
    if (rest == u"repository/branches"_s) {
        return askGitHub(m_github, "GET", base + u"/git/matching-refs/heads"_s, {}, [done](const HttpResponse &r) {
            QJsonArray list;
            for (const QJsonValue v : QJsonDocument::fromJson(r.body).array())
                list.append(QJsonObject{{u"name"_s, v.toObject().value(u"ref"_s).toString().mid(11)}});
            done(jsonAnswer(r.status, list));
        });
    }
    if (rest == u"repository/tree"_s)
        return treeListing(repo, request, done);
    if (rest.startsWith(u"repository/blobs/"_s) && rest.endsWith(u"/raw"_s)) {
        const QString sha = rest.mid(17).chopped(4);
        return askGitHub(m_github, "GET", base + u"/git/blobs/"_s + sha, {}, done, "application/vnd.github.raw+json");
    }
    if (rest.startsWith(u"repository/files/"_s) && rest.endsWith(u"/raw"_s)) {
        const QString file = decoded(rest.mid(17).chopped(4));
        const QString commit = commitOf(repo, query.queryItemValue(u"ref"_s, QUrl::FullyDecoded));
        return askGitHub(
                m_github, "GET",
                base + u"/contents/"_s + QString::fromLatin1(QUrl::toPercentEncoding(file, "/")) + u"?ref="_s + commit,
                {}, [this, base, done](const HttpResponse &r) {
                    if (r.status != 200)
                        return done(r);
                    askGitHub(m_github, "GET", base + u"/git/blobs/"_s + objectOf(r).value(u"sha"_s).toString(), {},
                              done, "application/vnd.github.raw+json");
                });
    }
    if (rest == u"repository/commits"_s && request.method == "GET") {
        return askGitHub(
                m_github, "GET",
                base + u"/commits?sha="_s + query.queryItemValue(u"ref_name"_s, QUrl::FullyEncoded) + u"&path="_s
                        + query.queryItemValue(u"path"_s, QUrl::FullyEncoded) + u"&per_page="_s
                        + query.queryItemValue(u"per_page"_s),
                {}, [done](const HttpResponse &r) {
                    if (r.status != 200)
                        return done(r);
                    QJsonArray list;
                    for (const QJsonValue v : QJsonDocument::fromJson(r.body).array()) {
                        const QJsonObject c = v.toObject().value(u"commit"_s).toObject();
                        const QJsonObject author = c.value(u"author"_s).toObject();
                        list.append(QJsonObject{{u"id"_s, v.toObject().value(u"sha"_s)},
                                                {u"title"_s, c.value(u"message"_s).toString().section(u'\n', 0, 0)},
                                                {u"message"_s, c.value(u"message"_s)},
                                                {u"author_name"_s, author.value(u"name"_s)},
                                                {u"authored_date"_s, author.value(u"date"_s)}});
                    }
                    done(jsonAnswer(200, list));
                });
    }
    if (rest == u"repository/commits"_s && request.method == "POST")
        return commitActions(repo, QJsonDocument::fromJson(request.body).object(), done);
    if (rest.startsWith(u"repository/files/"_s) && request.method == "POST")
        return putFile(repo, decoded(rest.mid(17)), QJsonDocument::fromJson(request.body).object(), done);
    done(notFound());
}

QString FakeGitLab::commitOf(const QString &repo, const QString &ref) const
{
    return brulion::github::isSha(ref) ? ref : m_github->head(repo, ref);
}

void FakeGitLab::treeListing(const QString &repo, const HttpRequest &request, HttpCallback done)
{
    const QUrlQuery query(request.url);
    const QString commit = commitOf(repo, query.queryItemValue(u"ref"_s, QUrl::FullyDecoded));
    const QString folder = query.queryItemValue(u"path"_s, QUrl::FullyDecoded);
    const bool recursive = query.queryItemValue(u"recursive"_s) == u"true"_s;
    const int perPage = std::min(pageSize, std::max(1, query.queryItemValue(u"per_page"_s).toInt()));
    const int page = std::max(1, query.queryItemValue(u"page"_s).toInt());
    const QString base = u"repos/"_s + repo;
    // A page of the entries (GitLab's id: Git's own, of folders too).
    const auto answer = [perPage, page, done](const QJsonArray &all) {
        QJsonArray slice;
        for (qsizetype i = qsizetype(page - 1) * perPage;
             i < std::min<qsizetype>(all.size(), qsizetype(page) * perPage); ++i)
            slice.append(all.at(i));
        HttpResponse r = jsonAnswer(200, slice);
        if (qsizetype(page) * perPage < all.size())
            r.headers.insert("x-next-page", QByteArray::number(page + 1));
        done(r);
    };
    if (!recursive) {
        // (One folder: GitHub's listing of its contents, which names its folders' trees.)
        const QString where = folder.isEmpty()
                                      ? QString()
                                      : QString(u'/' + QString::fromLatin1(QUrl::toPercentEncoding(folder, "/")));
        return askGitHub(m_github, "GET", base + u"/contents"_s + where + u"?ref="_s + commit, {},
                         [answer, done](const HttpResponse &r) {
                             if (r.status != 200)
                                 return done(notFound());
                             QJsonArray all;
                             for (const QJsonValue v : QJsonDocument::fromJson(r.body).array()) {
                                 const QJsonObject e = v.toObject();
                                 const bool dir = e.value(u"type"_s).toString() == u"dir"_s;
                                 all.append(QJsonObject{{u"id"_s, e.value(u"sha"_s)},
                                                        {u"name"_s, e.value(u"name"_s)},
                                                        {u"type"_s, dir ? u"tree"_s : u"blob"_s},
                                                        {u"path"_s, e.value(u"path"_s)},
                                                        {u"mode"_s, dir ? u"040000"_s : u"100644"_s}});
                             }
                             answer(all);
                         });
    }
    askGitHub(m_github, "GET", base + u"/git/commits/"_s + commit, {},
              [this, base, folder, answer, done](const HttpResponse &c) {
                  if (c.status != 200)
                      return done(notFound());
                  const QString tree = objectOf(c).value(u"tree"_s).toObject().value(u"sha"_s).toString();
                  askGitHub(m_github, "GET", base + u"/git/trees/"_s + tree + u"?recursive=1"_s, {},
                            [folder, answer, done](const HttpResponse &t) {
                                const QString prefix = folder.isEmpty() ? QString() : QString(folder + u'/');
                                QJsonArray all;
                                for (const QJsonValue v : objectOf(t).value(u"tree"_s).toArray()) {
                                    const QJsonObject e = v.toObject();
                                    const QString path = e.value(u"path"_s).toString();
                                    if (!path.startsWith(prefix))
                                        continue;
                                    all.append(QJsonObject{{u"id"_s, e.value(u"sha"_s)},
                                                           {u"name"_s, path.section(u'/', -1)},
                                                           {u"type"_s, e.value(u"type"_s)},
                                                           {u"path"_s, path},
                                                           {u"mode"_s, e.value(u"mode"_s)}});
                                }
                                if (all.isEmpty() && !folder.isEmpty())
                                    return done(notFound());
                                answer(all);
                            });
              });
}

void FakeGitLab::commitActions(const QString &repo, const QJsonObject &body, HttpCallback done)
{
    const QString branch = body.value(u"branch"_s).toString();
    QMap<QString, std::optional<QByteArray>> changes;
    for (const QJsonValue v : body.value(u"actions"_s).toArray()) {
        const QJsonObject a = v.toObject();
        const QString path = a.value(u"file_path"_s).toString();
        const QString action = a.value(u"action"_s).toString();
        const bool there = m_github->file(repo, branch, path).has_value();
        if (action == u"create"_s && there)
            return done(jsonAnswer(400, QJsonObject{{u"message"_s, u"A file with this name already exists"_s}}));
        if (action != u"create"_s && !there)
            return done(jsonAnswer(400, QJsonObject{{u"message"_s, u"A file with this name doesn't exist"_s}}));
        // (Content is text unless `encoding` is base64.)
        const QString content = a.value(u"content"_s).toString();
        const QByteArray bytes = a.value(u"encoding"_s).toString() == u"base64"_s
                                         ? QByteArray::fromBase64(content.toLatin1())
                                         : content.toUtf8();
        changes.insert(path, action == u"delete"_s ? std::nullopt : std::optional(bytes));
    }
    const QString commit = m_github->push(repo, branch, changes, body.value(u"commit_message"_s).toString());
    done(jsonAnswer(201, QJsonObject{{u"id"_s, commit}}));
}

void FakeGitLab::putFile(const QString &repo, const QString &path, const QJsonObject &body, HttpCallback done)
{
    const QString branch = body.value(u"branch"_s).toString();
    if (m_github->file(repo, branch, path))
        return done(jsonAnswer(400, QJsonObject{{u"message"_s, u"A file with this name already exists"_s}}));
    m_github->push(repo, branch, {{path, QByteArray::fromBase64(body.value(u"content"_s).toString().toLatin1())}},
                   body.value(u"commit_message"_s).toString());
    done(jsonAnswer(201, QJsonObject{{u"file_path"_s, path}, {u"branch"_s, branch}}));
}

} // namespace githubtest
