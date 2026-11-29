#include "acp/remoteterminal.h"

#include <QJsonValue>
#include <QTimer>

#include <algorithm>
#include <chrono>
#include <cmath>

using namespace Qt::StringLiterals;

namespace brulion::acp {

namespace {

/// A whole number within 1…max, else nullopt.
std::optional<int> countOf(const QJsonValue &v, int max)
{
    if (!v.isDouble())
        return std::nullopt;
    const double d = v.toDouble();
    if (d != std::floor(d) || d < 1 || d > max)
        return std::nullopt;
    return int(d);
}

} // namespace

QJsonObject TerminalSize::toJson() const
{
    return QJsonObject{{u"columns"_s, columns}, {u"rows"_s, rows}};
}

std::optional<TerminalSize> TerminalSize::fromJson(const QJsonObject &o)
{
    const std::optional<int> columns = countOf(o.value(u"columns"_s), MaxTerminalColumns);
    const std::optional<int> rows = countOf(o.value(u"rows"_s), MaxTerminalRows);
    if (!columns || !rows)
        return std::nullopt;
    return TerminalSize{*columns, *rows};
}

QJsonObject RemoteTerminalOpen::toJson() const
{
    QJsonObject o = TerminalSize{columns, rows}.toJson();
    if (!worktree.isEmpty())
        o.insert(u"worktree"_s, worktree);
    if (!thread.isEmpty())
        o.insert(u"thread"_s, thread);
    return o;
}

std::optional<RemoteTerminalOpen> RemoteTerminalOpen::fromJson(const QJsonObject &o)
{
    const QJsonValue worktree = o.value(u"worktree"_s);
    const QJsonValue thread = o.value(u"thread"_s);
    if ((!worktree.isUndefined() && !worktree.isString()) || (!thread.isUndefined() && !thread.isString()))
        return std::nullopt;
    RemoteTerminalOpen open{worktree.toString()};
    open.thread = thread.toString();
    if (o.contains(u"columns"_s) || o.contains(u"rows"_s)) {
        const std::optional<TerminalSize> size = TerminalSize::fromJson(o);
        if (!size)
            return std::nullopt;
        open.columns = size->columns;
        open.rows = size->rows;
    }
    return open;
}

void TerminalBacklog::append(const QByteArray &bytes)
{
    m_bytes.append(bytes);
    if (const qsizetype over = m_bytes.size() - m_limit; over > 0) {
        m_bytes.remove(0, over);
        m_start += over;
    }
}

TerminalBacklog::Slice TerminalBacklog::since(qint64 from, qsizetype max) const
{
    const qint64 at = std::clamp(from, m_start, end());
    const QByteArray data = m_bytes.mid(qsizetype(at - m_start), max);
    return Slice{at, data, at + data.size()};
}

namespace {

qint64 monotonicMs()
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch())
            .count();
}

} // namespace

RemoteTerminal::RemoteTerminal(sync::HttpTransport *transport, const QUrl &base, const QString &token, QObject *parent)
    : QObject(parent), m_transport(transport), m_base(base), m_token(token)
{ }

RemoteTerminal::~RemoteTerminal()
{
    stop();
}

sync::HttpRequest RemoteTerminal::request(const QByteArray &method, const QString &endpoint,
                                          const QJsonObject *body) const
{
    return remoteRequest(method, m_base, endpoint, m_token, body);
}

void RemoteTerminal::start(const QString &project, const RemoteTerminalOpen &open)
{
    if (m_asked || m_over)
        return;
    m_asked = true; // (once: a second start() while the first waits would open another one there)
    const QJsonObject body = open.toJson();
    const std::weak_ptr<bool> alive = m_alive;
    m_transport->send(request("POST", u"projects/%1/terminals"_s.arg(project), &body),
                      [this, alive](const sync::HttpResponse &response) {
                          if (alive.expired() || m_over)
                              return;
                          QJsonObject o;
                          const RemoteError e = remoteErrorOf(response, &o);
                          const QString id = o.value(u"terminal"_s).toString();
                          if (e.failed() || id.isEmpty()) {
                              m_over = true;
                              Q_EMIT failed(e.failed() ? e.detail : u"the host named no terminal"_s, e.code);
                              return;
                          }
                          m_id = id;
                          Q_EMIT started();
                          flush();
                          sendSize();
                          poll();
                      });
}

bool RemoteTerminal::write(const QByteArray &bytes)
{
    if (m_over)
        return false;
    for (qsizetype at = 0; at < bytes.size(); at += MaxTerminalInputBytes)
        m_input.append(bytes.mid(at, MaxTerminalInputBytes));
    flush();
    return true;
}

void RemoteTerminal::resize(int columns, int rows)
{
    const TerminalSize size{std::clamp(columns, 1, MaxTerminalColumns), std::clamp(rows, 1, MaxTerminalRows)};
    if (m_size == size)
        return;
    m_size = size;
    sendSize();
}

void RemoteTerminal::stop()
{
    if (m_over)
        return;
    m_over = true;
    if (!m_id.isEmpty())
        m_transport->send(request("DELETE", u"terminals/%1"_s.arg(m_id), nullptr), [](const sync::HttpResponse &) { });
}

void RemoteTerminal::post(const QString &endpoint, const QJsonObject &body,
                          std::function<void(const RemoteError &error)> done)
{
    const std::weak_ptr<bool> alive = m_alive;
    m_transport->send(request("POST", endpoint, &body),
                      [alive, done = std::move(done)](const sync::HttpResponse &response) {
                          // (Stopped meanwhile: what `done` starts asks m_over itself.)
                          if (!alive.expired())
                              done(remoteErrorOf(response));
                      });
}

void RemoteTerminal::flush()
{
    if (m_over || m_id.isEmpty() || m_sending || m_input.isEmpty())
        return;
    m_sending = true;
    post(u"terminals/%1/input"_s.arg(m_id), QJsonObject{{u"data"_s, QString::fromLatin1(m_input.first().toBase64())}},
         [this](const RemoteError &e) {
             m_sending = false;
             if (e.status == 409) { // (the program ended: the output's poll tells)
                 m_input.clear();
                 return;
             }
             if (e.failed()) {
                 retry(e, &RemoteTerminal::flush);
                 return;
             }
             m_input.removeFirst();
             flush();
         });
}

void RemoteTerminal::sendSize()
{
    if (m_over || m_id.isEmpty() || m_sizing || !m_size)
        return;
    m_sizing = true;
    const TerminalSize size = *m_size;
    post(u"terminals/%1/resize"_s.arg(m_id), size.toJson(), [this, size](const RemoteError &e) {
        m_sizing = false;
        if (e.failed())
            retry(e, &RemoteTerminal::sendSize);
        else if (m_size != size)
            sendSize(); // (a newer one came meanwhile)
    });
}

// (Asked only while it runs: after the start, an answer, a wait after a failure.)
void RemoteTerminal::poll()
{
    sync::HttpRequest r =
            request("GET", u"terminals/%1/output?from=%2&wait=%3"_s.arg(m_id).arg(m_next).arg(m_waitSeconds), nullptr);
    r.timeoutMs += m_waitSeconds * 1000;
    const std::weak_ptr<bool> alive = m_alive;
    m_transport->send(r, [this, alive](const sync::HttpResponse &response) {
        if (alive.expired() || m_over)
            return;
        QJsonObject o;
        const RemoteError e = remoteErrorOf(response, &o);
        if (e.failed()) {
            retry(e, &RemoteTerminal::poll);
            return;
        }
        m_failures = 0;
        m_failingSince.reset();
        received(o);
    });
}

void RemoteTerminal::received(const QJsonObject &output)
{
    const std::weak_ptr<bool> alive = m_alive;
    const QByteArray data = QByteArray::fromBase64(output.value(u"data"_s).toString().toLatin1());
    m_next = std::max<qint64>(m_next, qint64(output.value(u"next"_s).toDouble()));
    if (!data.isEmpty())
        Q_EMIT dataReceived(data);
    if (alive.expired() || m_over) // (gone or stopped by whoever took the bytes)
        return;
    if (!output.value(u"exited"_s).toBool()) {
        poll();
        return;
    }
    m_over = true;
    Q_EMIT finished(output.value(u"exitCode"_s).toInt(-1));
}

void RemoteTerminal::retry(const RemoteError &error, void (RemoteTerminal::*again)())
{
    // Only a host away (no answer, its server's error) is tried again; anything else ends it.
    if (error.kind != RemoteError::Kind::Network && error.kind != RemoteError::Kind::Server) {
        lost(error.kind == RemoteError::Kind::Unauthorized ? u"this device is not paired with that computer any more"_s
                                                           : error.detail,
             error.code);
        return;
    }
    const qint64 now = monotonicMs();
    if (!m_failingSince)
        m_failingSince = now;
    if (now - *m_failingSince > m_unreachableMs) {
        lost(error.detail);
        return;
    }
    const int delay = m_retryDelays.at(std::min<int>(m_failures++, int(m_retryDelays.size()) - 1));
    const std::weak_ptr<bool> alive = m_alive;
    QTimer::singleShot(delay, this, [this, alive, again] {
        if (!alive.expired() && !m_over)
            (this->*again)();
    });
}

void RemoteTerminal::lost(const QString &why, const QString &code)
{
    if (m_over)
        return;
    m_over = true;
    Q_EMIT failed(why, code);
}

} // namespace brulion::acp
