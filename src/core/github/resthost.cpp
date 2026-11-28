#include "github/resthost.h"

#include "log/categories.h"

#include <QPointer>
#include <QTimer>

using namespace Qt::StringLiterals;

namespace brulion::github {

namespace {

constexpr int kCancelledStatus = -1;

} // namespace

RestHost::RestHost(sync::HttpTransport *transport, const QUrl &base, QObject *parent)
    : RepoHost(parent), m_transport(transport), m_base(base)
{
}

RestHost::~RestHost() = default;

void RestHost::setToken(const QString &token)
{
    m_token = token.trimmed();
    m_secret.reset(m_token);
}

void RestHost::cancel()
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

void RestHost::request(const QByteArray &method, const QString &path, const QJsonDocument &body, Raw done)
{
    sync::HttpRequest r;
    r.method = method;
    QUrl url = m_base;
    const QString root = m_base.path().endsWith(u'/') ? m_base.path() : QString(m_base.path() + u'/');
    url.setPath(root + apiPrefix() + path.section(u'?', 0, 0), QUrl::TolerantMode);
    if (path.contains(u'?'))
        url.setQuery(path.section(u'?', 1), QUrl::TolerantMode);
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

template<typename T>
void RestHost::unsupported(const Done<T> &done)
{
    QTimer::singleShot(0, this, [done, host = m_name] {
        done(GitHubError::make(GitHubError::Code::Validation, u"Not on a %1 server"_s.arg(host)), T{});
    });
}

void RestHost::unsupported(const Finished &done)
{
    QTimer::singleShot(0, this, [done, host = m_name] {
        done(GitHubError::make(GitHubError::Code::Validation, u"Not on a %1 server"_s.arg(host)));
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
