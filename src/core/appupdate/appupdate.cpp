// Is a newer Brulion released? (appupdate.h): a facade over brulion-appupdate (Rust, docs/RUST.md;
// the bridge is rust/crates/brulion-bridge/src/appupdate.rs). The versions and GitHub's answer are
// Rust's; UpdateChecker keeps the QNetworkAccessManager and asks Rust's state machine what to send,
// when to abort a reply and what the reply means. tst_appupdate_differential keeps a frozen copy of
// the C++ this replaced and checks both against it.
#include "appupdate.h"

#include "bridge/qstring.h"
#include "brulion-bridge/appupdate.rs.h"

#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>

using namespace Qt::StringLiterals;

namespace brulion::appupdate {

namespace {

namespace rsa = rs::appupdate;

/// Rust counts sizes unsigned; a negative one (never a real size) is none.
quint64 unsignedOf(qint64 bytes)
{
    return quint64(qMax<qint64>(bytes, 0));
}

} // namespace

QUrl latestReleaseApiUrl()
{
    return QUrl(bridge::toQString(rsa::latest_release_api_url()));
}

QUrl releasePageUrl(const QString &version)
{
    const bridge::Utf8 utf8(version);
    return QUrl(bridge::toQString(rsa::release_page_url(utf8.str())));
}

QString normalizedVersion(const QString &text)
{
    const bridge::Utf8 utf8(text);
    return bridge::toQString(rsa::normalized_version(utf8.str()));
}

bool isNewerVersion(const QString &candidate, const QString &current)
{
    const bridge::Utf8 newer(candidate);
    const bridge::Utf8 base(current);
    return rsa::is_newer_version(newer.str(), base.str());
}

QString versionFromRelease(const QByteArray &json)
{
    return bridge::toQString(rsa::version_from_release(bridge::toSlice(json)));
}

struct UpdateChecker::State {
    explicit State(const QUrl &apiUrl)
        : checker(rsa::checker_new(bridge::Utf8(apiUrl.toString(QUrl::FullyEncoded)).str()))
    { }
    rust::Box<rsa::Checker> checker;
};

UpdateChecker::UpdateChecker(const QUrl &apiUrl, QObject *parent)
    : QObject(parent), m_apiUrl(apiUrl), m_state(std::make_unique<State>(apiUrl))
{ }

UpdateChecker::~UpdateChecker() = default;

void UpdateChecker::setMaxBytes(qint64 bytes)
{
    m_state->checker->set_max_bytes(unsignedOf(bytes));
}

void UpdateChecker::check()
{
    if (m_reply)
        return;
    const rsa::Check next = m_state->checker->check();
    if (!next.send)
        return;
    if (!m_manager)
        m_manager = new QNetworkAccessManager(this);
    QNetworkRequest request(m_apiUrl);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::NoLessSafeRedirectPolicy);
    request.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    for (const rsa::Header &header : next.request.headers)
        request.setRawHeader(bridge::toQString(header.name).toLatin1(), bridge::toQString(header.value).toLatin1());
    request.setTransferTimeout(int(next.request.timeout_ms));
    m_tooLarge = false;
    QNetworkReply *reply = m_manager->get(request);
    m_reply = reply;
    const auto limit = [this, reply](qint64 bytes) {
        if (m_state->checker->exceeds_limit(unsignedOf(bytes)) && !m_tooLarge) {
            m_tooLarge = true;
            reply->abort();
        }
    };
    connect(reply, &QNetworkReply::metaDataChanged, this,
            [reply, limit] { limit(reply->header(QNetworkRequest::ContentLengthHeader).toLongLong()); });
    connect(reply, &QNetworkReply::downloadProgress, this, [limit](qint64 received, qint64) { limit(received); });
    connect(reply, &QNetworkReply::finished, this, [this, reply] { finish(reply); });
}

void UpdateChecker::finish(QNetworkReply *reply)
{
    reply->deleteLater();
    m_reply = nullptr;
    const int status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
    const bool hasError = reply->error() != QNetworkReply::NoError;
    const bridge::Utf8 error(hasError ? reply->errorString() : QString());
    const QByteArray body = reply->readAll();
    const rsa::Outcome outcome = m_state->checker->finish(quint16(qBound(0, status, 65535)), hasError, error.str(),
                                                          bridge::toSlice(body), m_tooLarge);
    if (outcome.ok)
        Q_EMIT checked(bridge::toQString(outcome.text));
    else
        Q_EMIT failed(bridge::toQString(outcome.text));
}

} // namespace brulion::appupdate
