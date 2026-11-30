// A host the acp tests answer (sync::HttpTransport): every request waits in `pending` until the
// test answers it — its endpoint under /acp/v1/, its JSON body and query read back.
#pragma once

#include "sync/http.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QList>
#include <QUrlQuery>

namespace brulion::acp::test {

using namespace Qt::StringLiterals;

/// A host the test answers: every request waits in `pending` until answered.
class FakeHost : public sync::HttpTransport {
public:
    struct Pending {
        sync::HttpRequest request;
        sync::HttpCallback done;
        QString endpoint() const
        {
            const QString path = request.url.path();
            const qsizetype at = path.indexOf(u"/acp/v1/"_s);
            return at < 0 ? path : path.mid(at + 8);
        }
        QJsonObject body() const { return QJsonDocument::fromJson(request.body).object(); }
        QUrlQuery query() const { return QUrlQuery(request.url); }
    };
    QList<Pending> pending;

    void send(const sync::HttpRequest &request, sync::HttpCallback done) override
    {
        pending.append({request, std::move(done)});
    }
    Pending take()
    {
        Q_ASSERT(!pending.isEmpty());
        return pending.takeFirst();
    }
    static sync::HttpResponse json(int status, const QJsonObject &o)
    {
        sync::HttpResponse r;
        r.status = status;
        r.body = QJsonDocument(o).toJson(QJsonDocument::Compact);
        r.headers.insert("content-type"_ba, "application/json"_ba);
        return r;
    }
    static sync::HttpResponse error(int status, const QString &code, const QString &message)
    {
        return json(status, QJsonObject{{u"error"_s, QJsonObject{{u"code"_s, code}, {u"message"_s, message}}}});
    }
};

} // namespace brulion::acp::test
