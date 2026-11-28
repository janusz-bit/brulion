#include "fakehost.h"

#include <QJsonArray>
#include <QJsonDocument>

using namespace Qt::StringLiterals;
using brulion::sync::HttpRequest;
using brulion::sync::HttpResponse;

namespace githubtest {

HttpResponse jsonAnswer(int status, const QJsonValue &value)
{
    HttpResponse r;
    r.status = status;
    r.headers.insert("content-type", "application/json");
    r.body = value.isArray() ? QJsonDocument(value.toArray()).toJson(QJsonDocument::Compact)
                             : QJsonDocument(value.toObject()).toJson(QJsonDocument::Compact);
    return r;
}

QJsonObject objectOf(const HttpResponse &response)
{
    return QJsonDocument::fromJson(response.body).object();
}

void askGitHub(FakeGitHub *github, const QByteArray &method, const QString &path, const QByteArray &body,
               std::function<void(const HttpResponse &)> then, const QByteArray &accept)
{
    HttpRequest request;
    request.method = method;
    request.url = QUrl(u"https://api.github.com/"_s + path, QUrl::TolerantMode);
    request.body = body;
    request.headers.emplaceBack("Authorization", "Bearer " + github->token.toUtf8());
    if (!accept.isEmpty())
        request.headers.emplaceBack("Accept", accept);
    github->send(request, std::move(then));
}

} // namespace githubtest
