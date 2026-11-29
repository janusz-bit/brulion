#include "acpterminals.h"

#include "acphost.h"
#include "pty.h"

#include <QJsonDocument>
#include <QTimer>
#include <QUrlQuery>

#include <algorithm>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::cli {

struct AcpTerminals::Terminal {
    QString id;
    QString device;
    platform::Pty pty;
    acp::TerminalBacklog backlog;
    bool exited = false;
    int exitCode = -1;
    /// The device's output request waiting for bytes, where it reads from, and its number (a
    /// wait's end that comes for an older one does nothing).
    http::Reply waiter;
    qint64 waiterFrom = 0;
    quint64 waiterSerial = 0;
};

namespace {

http::Response noTerminal()
{
    return apiError(404, u"no_terminal"_s, u"No such terminal: its program ended here"_s);
}

std::optional<http::Response> only(const QByteArray &method, const QByteArray &allowed)
{
    if (method == allowed)
        return std::nullopt;
    return apiError(405, u"method"_s, u"Method not allowed"_s);
}

} // namespace

AcpTerminals::AcpTerminals(QObject *parent) : QObject(parent) { }

AcpTerminals::~AcpTerminals()
{
    for (Terminal *t : std::as_const(m_terminals))
        delete t; // (Pty's destructor hangs up on the program and reaps it)
}

bool AcpTerminals::available()
{
    return platform::Pty::available();
}

std::optional<http::Response> AcpTerminals::headers(const QStringList &parts, const QByteArray &method, qint64 *maxBody)
{
    if (parts.size() == 2)
        return only(method, "DELETE"_ba);
    const QString action = parts.size() == 3 ? parts.at(2) : QString();
    if (action == u"output")
        return only(method, "GET"_ba);
    if (action != u"input" && action != u"resize")
        return apiError(404, u"not_found"_s, u"Not found"_s);
    *maxBody = action == u"input" ? MaxInputBodyBytes : MaxResizeBodyBytes;
    return only(method, "POST"_ba);
}

http::Response AcpTerminals::open(const QString &device, const QString &folder, const acp::RemoteTerminalOpen &open)
{
    if (!available())
        return apiError(404, u"no_terminals"_s, u"This computer runs no terminals"_s);
    const auto mine = std::ranges::count_if(m_terminals, [&](const Terminal *t) { return t->device == device; });
    if (mine >= acp::MaxTerminalsPerDevice)
        return apiError(429, u"too_many_terminals"_s,
                        u"%1 terminals of this device are open here: close one"_s.arg(acp::MaxTerminalsPerDevice));
    auto t = std::make_unique<Terminal>();
    t->id = u"t_%1"_s.arg(m_next++);
    t->device = device;
    QString error;
    if (!t->pty.start(platform::Pty::userShell(), {}, folder, platform::Pty::defaultEnvironment(), open.columns,
                      open.rows, &error))
        return apiError(500, u"terminal_failed"_s, u"The terminal did not start: %1"_s.arg(error));
    Terminal *raw = t.release();
    m_terminals.insert(raw->id, raw);
    const QString id = raw->id;
    connect(&raw->pty, &platform::Pty::dataReceived, this, [this, id](const QByteArray &bytes) {
        if (Terminal *found = m_terminals.value(id)) {
            found->backlog.append(bytes);
            answer(found);
        }
    });
    connect(&raw->pty, &platform::Pty::finished, this, [this, id](int exitCode, bool) {
        if (Terminal *found = m_terminals.value(id)) {
            found->exited = true;
            found->exitCode = exitCode;
            answer(found);
        }
    });
    return http::Response::json(201, QJsonObject{{u"terminal"_s, id}});
}

void AcpTerminals::request(const QString &device, const QStringList &parts, const http::Request &request,
                           const http::Reply &reply)
{
    Terminal *t = parts.size() >= 2 ? m_terminals.value(parts.at(1)) : nullptr;
    if (!t || t->device != device) {
        reply.send(noTerminal());
        return;
    }
    if (parts.size() == 2) { // DELETE
        remove(t->id);
        reply.send(http::Response::empty(204));
        return;
    }
    if (parts.at(2) == u"output") {
        output(t, request, reply);
        return;
    }
    const QJsonObject body = QJsonDocument::fromJson(request.body).object();
    reply.send(parts.at(2) == u"resize" ? resize(t, body) : input(t, body));
}

http::Response AcpTerminals::resize(Terminal *t, const QJsonObject &body)
{
    const std::optional<acp::TerminalSize> size = acp::TerminalSize::fromJson(body);
    if (!size)
        return apiError(400, u"bad_size"_s, u"The size does not read"_s);
    t->pty.resize(size->columns, size->rows);
    return http::Response::empty(204);
}

http::Response AcpTerminals::input(Terminal *t, const QJsonObject &body)
{
    const QJsonValue data = body.value(u"data"_s);
    const auto bytes =
            QByteArray::fromBase64Encoding(data.toString().toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
    if (!data.isString() || !bytes || bytes.decoded.size() > acp::MaxTerminalInputBytes)
        return apiError(400, u"bad_input"_s, u"The input does not read"_s);
    if (t->exited || !t->pty.write(bytes.decoded))
        return apiError(409, u"terminal_ended"_s, u"The terminal's program ended"_s);
    return http::Response::empty(204);
}

void AcpTerminals::output(Terminal *t, const http::Request &request, const http::Reply &reply)
{
    const QUrlQuery query(QString::fromLatin1(request.query));
    const qint64 from = std::max<qint64>(0, query.queryItemValue(u"from"_s).toLongLong());
    const int wait = std::clamp(query.queryItemValue(u"wait"_s).toInt(), 0, m_maxWaitSeconds);
    if (t->waiter.alive())
        answer(t); // (one read at a time: an older one is answered at once)
    t->waiter = reply;
    t->waiterFrom = from;
    const quint64 serial = ++t->waiterSerial;
    if (t->backlog.end() > from || t->exited || wait == 0) {
        answer(t);
        return;
    }
    const QString id = t->id;
    QTimer::singleShot(wait * 1000, this, [this, id, serial] {
        Terminal *found = m_terminals.value(id);
        if (found && found->waiterSerial == serial)
            answer(found);
    });
}

void AcpTerminals::answer(Terminal *t)
{
    const http::Reply reply = std::exchange(t->waiter, http::Reply());
    if (!reply.alive())
        return;
    const acp::TerminalBacklog::Slice slice = t->backlog.since(t->waiterFrom, acp::MaxTerminalAnswerBytes);
    // (Ended: told once every byte of it was read.)
    const bool over = t->exited && slice.next == t->backlog.end();
    QJsonObject o{{u"from"_s, double(slice.from)},
                  {u"data"_s, QString::fromLatin1(slice.data.toBase64())},
                  {u"next"_s, double(slice.next)},
                  {u"exited"_s, over}};
    if (over)
        o.insert(u"exitCode"_s, t->exitCode);
    reply.send(http::Response::json(200, o));
}

void AcpTerminals::remove(const QString &id)
{
    Terminal *t = m_terminals.take(id);
    if (!t)
        return;
    if (t->waiter.alive())
        t->waiter.send(noTerminal());
    t->pty.disconnect(this);
    delete t;
}

void AcpTerminals::keepDevices(const QStringList &paired)
{
    const QStringList ids = m_terminals.keys();
    for (const QString &id : ids) {
        if (!paired.contains(m_terminals.value(id)->device))
            remove(id);
    }
}

} // namespace brulion::cli
