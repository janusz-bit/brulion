#include "fakeforgejo.h"

#include "github/gitobjects.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QUrlQuery>

#include <memory>

using namespace Qt::StringLiterals;
using brulion::sync::HttpCallback;
using brulion::sync::HttpRequest;
using brulion::sync::HttpResponse;

namespace githubtest {

namespace {

HttpResponse jsonAnswer(int status, const QJsonValue &value)
{
    HttpResponse r;
    r.status = status;
    r.headers.insert("content-type", "application/json");
    r.body = value.isArray() ? QJsonDocument(value.toArray()).toJson(QJsonDocument::Compact)
                             : QJsonDocument(value.toObject()).toJson(QJsonDocument::Compact);
    return r;
}

QJsonObject objectOf(const HttpResponse &r)
{
    return QJsonDocument::fromJson(r.body).object();
}

} // namespace

void FakeForgejo::github(const QByteArray &method, const QString &path, const QByteArray &body,
                         std::function<void(const HttpResponse &)> then, const QByteArray &accept)
{
    HttpRequest request;
    request.method = method;
    request.url = QUrl(u"https://api.github.com/"_s + path, QUrl::TolerantMode);
    request.body = body;
    request.headers.emplaceBack("Authorization", "Bearer " + m_github->token.toUtf8());
    if (!accept.isEmpty())
        request.headers.emplaceBack("Accept", accept);
    m_github->send(request, std::move(then));
}

void FakeForgejo::send(const HttpRequest &request, HttpCallback done)
{
    const QString full = request.url.path(QUrl::FullyEncoded);
    const qsizetype at = full.indexOf(u"/api/v1/"_s);
    const QString path = at < 0 ? full : full.mid(at + 8);
    const QUrlQuery query(request.url);
    log.append(QString::fromLatin1(request.method) + u' ' + path);
    // (A token there: "token <it>"; none — reads of public repositories only, as on GitHub.)
    const QStringList parts = path.split(u'/');
    if (path == u"user"_s)
        return github("GET", u"user"_s, {}, done);
    if (parts.size() < 3 || parts.at(0) != u"repos"_s)
        return done(jsonAnswer(404, QJsonObject{{u"message"_s, u"Not Found"_s}}));
    const QString repo = parts.at(1) + u'/' + parts.at(2);
    const QString rest = parts.mid(3).join(u'/');
    const QString base = u"repos/"_s + repo;
    if (rest.isEmpty())
        return github("GET", base, {}, done);
    if (rest.startsWith(u"branches/"_s)) {
        return github("GET", base + u'/' + rest, {}, [done](const HttpResponse &r) {
            if (r.status != 200)
                return done(r);
            const QJsonObject b = objectOf(r);
            done(jsonAnswer(200, QJsonObject{{u"name"_s, b.value(u"name"_s)},
                                             {u"commit"_s, QJsonObject{{u"id"_s, b.value(u"commit"_s).toObject().value(u"sha"_s)}}}}));
        });
    }
    if (rest == u"branches"_s) {
        return github("GET", base + u"/git/matching-refs/heads"_s, {}, [done](const HttpResponse &r) {
            QJsonArray list;
            for (const QJsonValue v : QJsonDocument::fromJson(r.body).array())
                list.append(QJsonObject{{u"name"_s, v.toObject().value(u"ref"_s).toString().mid(11)}});
            done(jsonAnswer(r.status == 200 ? 200 : r.status, list));
        });
    }
    if (rest.startsWith(u"git/commits/"_s)) {
        return github("GET", base + u'/' + rest, {}, [done](const HttpResponse &r) {
            if (r.status != 200)
                return done(r);
            done(jsonAnswer(200, QJsonObject{{u"sha"_s, objectOf(r).value(u"sha"_s)},
                                             {u"commit"_s, QJsonObject{{u"tree"_s, objectOf(r).value(u"tree"_s)}}}}));
        });
    }
    if (rest.startsWith(u"git/trees/"_s)) {
        const bool recursive = query.queryItemValue(u"recursive"_s) == u"true"_s;
        return github("GET", base + u'/' + rest + (recursive ? u"?recursive=1"_s : QString()), {}, done);
    }
    if (rest.startsWith(u"git/blobs/"_s)) {
        return github("GET", base + u'/' + rest, {}, [done](const HttpResponse &r) {
            if (r.status != 200)
                return done(r);
            done(jsonAnswer(200, QJsonObject{{u"encoding"_s, u"base64"_s},
                                             {u"content"_s, QString::fromLatin1(r.body.toBase64())}}));
        }, "application/vnd.github.raw+json");
    }
    if (rest == u"commits"_s) {
        return github("GET",
                      base + u"/commits?sha="_s + query.queryItemValue(u"sha"_s, QUrl::FullyEncoded) + u"&path="_s
                              + query.queryItemValue(u"path"_s, QUrl::FullyEncoded) + u"&per_page="_s
                              + query.queryItemValue(u"limit"_s),
                      {}, done);
    }
    if (rest.startsWith(u"raw/"_s)) {
        const QString file = rest.mid(4);
        return github("GET", base + u"/contents/"_s + file + u"?ref="_s + query.queryItemValue(u"ref"_s, QUrl::FullyEncoded), {},
                      [this, base, done](const HttpResponse &r) {
                          if (r.status != 200)
                              return done(r);
                          const QString sha = objectOf(r).value(u"sha"_s).toString();
                          github("GET", base + u"/git/blobs/"_s + sha, {}, done, "application/vnd.github.raw+json");
                      });
    }
    if (rest == u"contents"_s && request.method == "POST")
        return changeFiles(base, QJsonDocument::fromJson(request.body).object(), done);
    if (rest.startsWith(u"contents"_s) && request.method == "GET")
        return github("GET", base + u'/' + rest + u"?ref="_s + query.queryItemValue(u"ref"_s, QUrl::FullyEncoded), {}, done);
    if (rest.startsWith(u"contents/"_s) && request.method == "POST") {
        const QJsonObject in = QJsonDocument::fromJson(request.body).object();
        const QJsonObject out{{u"message"_s, in.value(u"message"_s)},
                              {u"content"_s, in.value(u"content"_s)},
                              {u"branch"_s, in.value(u"branch"_s)}};
        return github("PUT", base + u'/' + rest, QJsonDocument(out).toJson(QJsonDocument::Compact),
                      [done](const HttpResponse &r) {
                          done(jsonAnswer(r.status == 200 || r.status == 201 ? 201 : r.status,
                                          QJsonObject{{u"commit"_s, QJsonObject{{u"sha"_s, objectOf(r).value(u"commit"_s).toObject().value(u"sha"_s)}}}}));
                      });
    }
    done(jsonAnswer(404, QJsonObject{{u"message"_s, u"Not Found"_s}}));
}

void FakeForgejo::changeFiles(const QString &repo, const QJsonObject &body, HttpCallback done)
{
    const QString branch = body.value(u"branch"_s).toString();
    const QString name = repo.mid(6);
    const QString head = m_github->head(name, branch);
    const QJsonArray files = body.value(u"files"_s).toArray();
    // Each named blob must be the file's now (else 422, as Forgejo answers a stale sha).
    for (const QJsonValue v : files) {
        const QJsonObject f = v.toObject();
        const std::optional<QByteArray> now = m_github->file(name, branch, f.value(u"path"_s).toString());
        const QString operation = f.value(u"operation"_s).toString();
        if (operation == u"create"_s && now)
            return done(jsonAnswer(422, QJsonObject{{u"message"_s, u"repository file already exists"_s}}));
        if (operation != u"create"_s) {
            if (!now || ::brulion::github::blobSha(*now) != f.value(u"sha"_s).toString())
                return done(jsonAnswer(422, QJsonObject{{u"message"_s, u"sha does not match"_s}}));
        }
    }
    // GitHub's blobs, a tree on the head's, a commit and the branch moved.
    auto entries = std::make_shared<QJsonArray>();
    auto next = std::make_shared<std::function<void(qsizetype)>>();
    *next = [=, this](qsizetype i) {
        if (i == files.size()) {
            github("GET", repo + u"/branches/"_s + branch, {}, [=, this](const HttpResponse &b) {
                const QString tree = objectOf(b).value(u"commit"_s).toObject().value(u"commit"_s).toObject().value(u"tree"_s).toObject().value(u"sha"_s).toString();
                const QJsonObject treeBody{{u"base_tree"_s, tree}, {u"tree"_s, *entries}};
                github("POST", repo + u"/git/trees"_s, QJsonDocument(treeBody).toJson(QJsonDocument::Compact),
                       [=, this](const HttpResponse &t) {
                           const QJsonObject commitBody{{u"message"_s, body.value(u"message"_s)},
                                                        {u"tree"_s, objectOf(t).value(u"sha"_s)},
                                                        {u"parents"_s, QJsonArray{head}}};
                           github("POST", repo + u"/git/commits"_s, QJsonDocument(commitBody).toJson(QJsonDocument::Compact),
                                  [=, this](const HttpResponse &c) {
                                      const QString commit = objectOf(c).value(u"sha"_s).toString();
                                      github("PATCH", repo + u"/git/refs/heads/"_s + branch,
                                             QJsonDocument(QJsonObject{{u"sha"_s, commit}}).toJson(QJsonDocument::Compact),
                                             [=](const HttpResponse &u) {
                                                 if (u.status != 200)
                                                     return done(u);
                                                 done(jsonAnswer(201, QJsonObject{{u"commit"_s, QJsonObject{{u"sha"_s, commit}}}}));
                                             });
                                  });
                       });
            });
            return;
        }
        const QJsonObject f = files.at(i).toObject();
        const QString path = f.value(u"path"_s).toString();
        if (f.value(u"operation"_s).toString() == u"delete"_s) {
            entries->append(QJsonObject{{u"path"_s, path}, {u"mode"_s, u"100644"_s}, {u"type"_s, u"blob"_s},
                                        {u"sha"_s, QJsonValue::Null}});
            return (*next)(i + 1);
        }
        const QJsonObject blob{{u"content"_s, f.value(u"content"_s)}, {u"encoding"_s, u"base64"_s}};
        github("POST", repo + u"/git/blobs"_s, QJsonDocument(blob).toJson(QJsonDocument::Compact),
               [=](const HttpResponse &r) {
                   entries->append(QJsonObject{{u"path"_s, path}, {u"mode"_s, u"100644"_s}, {u"type"_s, u"blob"_s},
                                               {u"sha"_s, objectOf(r).value(u"sha"_s)}});
                   (*next)(i + 1);
               });
    };
    (*next)(0);
}

} // namespace githubtest
