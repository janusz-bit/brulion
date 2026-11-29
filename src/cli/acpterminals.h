#pragma once
// The terminals `acp serve --projects` runs for paired devices (acp/remoteterminal.h has the API): the
// user's shell on a pseudo-terminal (platform::Pty) in a project's folder or a thread's worktree, its
// output kept (acp::TerminalBacklog) until the device reads it with a long poll, its input and size
// from the device. Each terminal is the device's that opened it; a device has
// acp::MaxTerminalsPerDevice at most. One ended terminal stays until it is read to its end and
// deleted (or the device is unpaired, or the server stops: every program is hung up on).
#include "acp/remoteterminal.h"
#include "http.h"

#include <QHash>
#include <QObject>
#include <QString>
#include <QStringList>

#include <memory>

namespace brulion::cli {

class AcpTerminals : public QObject {
    Q_OBJECT

public:
    explicit AcpTerminals(QObject *parent = nullptr);
    ~AcpTerminals() override;

    /// Whether this computer can run terminals (a pty here).
    static bool available();
    /// POST projects/<id>/terminals of `device`, its place's folder told: {terminal}.
    http::Response open(const QString &device, const QString &folder, const acp::RemoteTerminalOpen &open);
    /// terminals/<t>[/input|resize|output] of `device` (`parts`: the endpoint split at "/").
    void request(const QString &device, const QStringList &parts, const http::Request &request,
                 const http::Reply &reply);
    /// Every terminal of a device not among `paired` ended and gone (it was unpaired).
    void keepDevices(const QStringList &paired);
    int count() const { return int(m_terminals.size()); }
    /// The longest an output request waits, in seconds (tests make it short).
    void setMaxWaitSeconds(int seconds) { m_maxWaitSeconds = seconds; }

    /// The bodies of input (MaxTerminalInputBytes as base64, its JSON around it) and of a size.
    static constexpr qint64 MaxInputBodyBytes = acp::MaxTerminalInputBytes * 4 / 3 + 1024;
    static constexpr qint64 MaxResizeBodyBytes = 1024;
    /// The headers' part of a request of terminals/…: 404, 405 or nullopt (fine) with its body's limit
    /// (`maxBody` left as it is for a request without one).
    static std::optional<http::Response> headers(const QStringList &parts, const QByteArray &method,
                                                 qint64 *maxBody);

private:
    struct Terminal;
    void output(Terminal *t, const http::Request &request, const http::Reply &reply);
    static http::Response resize(Terminal *t, const QJsonObject &body);
    static http::Response input(Terminal *t, const QJsonObject &body);
    void answer(Terminal *t);
    void remove(const QString &id);

    QHash<QString, Terminal *> m_terminals;
    int m_next = 1;
    int m_maxWaitSeconds = 25;
};

} // namespace brulion::cli
