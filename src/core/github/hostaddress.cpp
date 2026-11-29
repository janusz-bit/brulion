#include "github/hostaddress.h"

#include "github/address.h"
#include "github/forgejo.h"
#include "github/gitlab.h"

#include <QJsonDocument>
#include <QJsonObject>

using namespace Qt::StringLiterals;

namespace brulion::github {

namespace {

/// `text` as an http(s) URL: an SSH remote's host over https, a bare "host/…" over https.
QUrl webAddress(const QString &text)
{
    if (text.startsWith(u"git@"_s)) {
        const qsizetype colon = text.indexOf(u':');
        if (colon < 0)
            return {};
        return QUrl(u"https://"_s + text.mid(4, colon - 4) + u'/' + text.mid(colon + 1), QUrl::StrictMode);
    }
    QUrl url(text.contains(u"://"_s) ? text : u"https://"_s + text, QUrl::StrictMode);
    if (url.scheme() == u"ssh"_s) {
        url.setScheme(u"https"_s);
        url.setUserName({});
        url.setPort(-1);
    }
    return url;
}

/// The kind a well-known server is.
std::optional<HostKind> knownKind(const QString &host)
{
    if (host == u"codeberg.org"_s)
        return HostKind::Forgejo;
    if (host == u"gitlab.com"_s)
        return HostKind::GitLab;
    return std::nullopt;
}

/// `segments` before `at` as the owner and the name; false when there are not both.
bool takeRepo(const QStringList &segments, qsizetype at, HostedRepo &repo)
{
    if (at < 2)
        return false;
    QString name = segments.at(at - 1);
    if (name.endsWith(u".git"_s))
        name.chop(4);
    repo.repo = RepoId{segments.mid(0, at - 1).join(u'/'), name};
    return !name.isEmpty();
}

/// The repository and what follows it, by the markers of GitLab ("/-/tree|blob/…") and Forgejo
/// ("/src/branch/…"), else the last segment as the name.
bool readPath(const QStringList &segments, HostedRepo &repo)
{
    const qsizetype dash = segments.indexOf(u"-"_s);
    if (dash >= 0) {
        repo.kind = HostKind::GitLab;
        const QString what = segments.value(dash + 1);
        repo.file = what == u"blob"_s;
        if (what == u"tree"_s || what == u"blob"_s)
            repo.refPath = segments.mid(dash + 2);
        return takeRepo(segments, dash, repo);
    }
    const qsizetype src = segments.indexOf(u"src"_s);
    if (src >= 2 && segments.value(src + 1) == u"branch"_s) {
        repo.kind = HostKind::Forgejo;
        repo.refPath = segments.mid(src + 2);
        // (Forgejo names a file and a folder alike: a note's name says a file.)
        repo.file = repo.refPath.size() >= 2 && repo.refPath.last().endsWith(u".md"_s, Qt::CaseInsensitive);
        return takeRepo(segments, src, repo);
    }
    return takeRepo(segments, segments.size(), repo);
}

/// An http(s) address of a server with no one's name or password in it.
bool isWebAddress(const QUrl &url)
{
    return url.isValid() && (url.scheme() == u"https"_s || url.scheme() == u"http"_s) && !url.host().isEmpty()
           && url.password().isEmpty() && url.userName().isEmpty();
}

/// The path's decoded segments; std::nullopt for a "." or ".." among them.
std::optional<QStringList> segmentsOf(const QUrl &url)
{
    QStringList segments;
    for (const QString &s : url.path(QUrl::FullyEncoded).split(u'/', Qt::SkipEmptyParts)) {
        const QString decoded = QUrl::fromPercentEncoding(s.toUtf8());
        if (decoded == u"."_s || decoded == u".."_s)
            return std::nullopt;
        segments.append(decoded);
    }
    return segments;
}

} // namespace

std::optional<HostedRepo> parseHostedAddress(const QString &text)
{
    const QString typed = text.trimmed();
    if (typed.isEmpty())
        return std::nullopt;
    if (const std::optional<RepoAddress> hub = parseRepoAddress(typed)) {
        return HostedRepo{QUrl(u"https://github.com"_s), HostKind::GitHub, RepoId{hub->owner, hub->name}, hub->refPath,
                          hub->file};
    }
    const QUrl url = webAddress(typed);
    if (!isWebAddress(url))
        return std::nullopt;
    const std::optional<QStringList> segments = segmentsOf(url);
    if (!segments)
        return std::nullopt;
    HostedRepo repo;
    QUrl server;
    server.setScheme(url.scheme());
    server.setHost(url.host());
    server.setPort(url.port());
    repo.server = server;
    repo.kind = knownKind(url.host());
    if (!readPath(*segments, repo))
        return std::nullopt;
    return repo;
}

void detectHost(sync::HttpTransport *transport, const QUrl &server, std::function<void(std::optional<HostKind>)> done)
{
    const auto ask = [transport, server](const QString &api, sync::HttpCallback then) {
        sync::HttpRequest r;
        r.method = "GET";
        QUrl url = server;
        url.setPath(server.path().endsWith(u'/') ? QString(server.path() + api) : QString(server.path() + u'/' + api));
        r.url = url;
        r.timeoutMs = 20000;
        r.headers.emplaceBack("Accept", "application/json");
        transport->send(r, std::move(then));
    };
    ask(u"api/v1/version"_s, [ask, done](const sync::HttpResponse &v1) {
        if (v1.status == 200 && QJsonDocument::fromJson(v1.body).object().contains(u"version"_s)) {
            done(HostKind::Forgejo);
            return;
        }
        // (GitLab's version wants a token on most servers: its 401 says GitLab as well.)
        ask(u"api/v4/version"_s, [done](const sync::HttpResponse &v4) {
            const bool gitlab = v4.status == 401 || (v4.status == 200 && QJsonDocument::fromJson(v4.body).isObject());
            done(gitlab ? std::optional(HostKind::GitLab) : std::nullopt);
        });
    });
}

namespace {

/// `server` with `path` (segments already encoded) after its own path.
QUrl under(const QUrl &server, const QString &path)
{
    QUrl url = server;
    const QString root = server.path().endsWith(u'/') ? server.path().chopped(1) : server.path();
    url.setPath(root + u'/' + path, QUrl::TolerantMode);
    return url;
}

QString repoPath(const RepoId &repo)
{
    return encodePath(repo.owner) + u'/' + encodePath(repo.name);
}

} // namespace

QUrl hostWebUrl(HostKind kind, const QUrl &server, const RepoId &repo, const QString &branch, const QString &folder)
{
    if (kind == HostKind::GitHub)
        return webUrl(repo.owner, repo.name, branch, folder);
    QString path = repoPath(repo);
    if (!branch.isEmpty()) {
        path += (kind == HostKind::GitLab ? u"/-/tree/"_s : u"/src/branch/"_s) + encodePath(branch);
        if (!folder.isEmpty())
            path += u'/' + encodePath(folder);
    }
    return under(server, path);
}

QUrl hostCommitUrl(HostKind kind, const QUrl &server, const RepoId &repo, const QString &sha)
{
    if (kind == HostKind::GitHub)
        return commitUrl(repo.owner, repo.name, sha);
    return under(server, repoPath(repo) + (kind == HostKind::GitLab ? u"/-/commit/"_s : u"/commit/"_s) + sha);
}

QUrl hostTokenUrl(HostKind kind, const QUrl &server)
{
    switch (kind) {
    case HostKind::Forgejo: return under(server, u"user/settings/applications"_s);
    case HostKind::GitLab: {
        QUrl url = under(server, u"-/user_settings/personal_access_tokens"_s);
        url.setQuery(u"name=Brulion&scopes=api"_s);
        return url;
    }
    case HostKind::GitHub: break;
    }
    return newTokenUrl();
}

std::unique_ptr<RepoHost> makeHost(HostKind kind, sync::HttpTransport *transport, const QUrl &server)
{
    switch (kind) {
    case HostKind::Forgejo: return std::make_unique<ForgejoClient>(transport, server);
    case HostKind::GitLab: return std::make_unique<GitLabClient>(transport, server);
    case HostKind::GitHub: break;
    }
    return std::make_unique<GitHubClient>(transport);
}

} // namespace brulion::github
