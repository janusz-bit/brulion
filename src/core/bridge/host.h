// brulion::bridge — what the host lends Rust while the app is Qt (docs/RUST.md R7): brulion-host's
// traits Clock, Http and Spawner implemented over QDateTime, QNetworkAccessManager and QProcess
// (bridge/hostffi.h, host.cpp). Requests and processes run on the QCoreApplication's thread,
// whichever thread asks, and report back there; they need a running event loop. No processes in
// the browser: a spawn fails to start there.
#pragma once

#include <QByteArray>
#include <QDateTime>
#include <QList>
#include <QObject>
#include <QPair>
#include <QString>

#include <functional>

namespace brulion::bridge {

/// The local time the host's clock gives Rust (tests, the app's --now); an empty function: the
/// system's again.
void setHostClock(std::function<QDateTime()> now);

/// A request's round trip through Rust (rs::host::probe_http).
struct HttpProbeResult {
    enum Outcome { Response, Network, Timeout, Cancelled };
    Outcome outcome = Network;
    int status = 0;
    QList<QPair<QByteArray, QByteArray>> headers;
    QByteArray body;
    QString error;
};

/// A process's round trip through Rust (rs::host::probe_process).
struct ProcessProbeResult {
    enum Exit { Code, Crashed, FailedToStart };
    Exit exit = FailedToStart;
    int code = 0;
    QByteArray stdOut;
    QByteArray stdErr;
    QString error;
};

/// Where the round trips through Rust come back (the bridge's tests and diagnostics): Rust code
/// sent a request or started a process through the host's implementations, and got this.
class HostProbe : public QObject {
    Q_OBJECT
public:
    static HostProbe &instance();

Q_SIGNALS:
    void httpDone(quint64 token, const brulion::bridge::HttpProbeResult &result);
    void processDone(quint64 token, const brulion::bridge::ProcessProbeResult &result);
};

} // namespace brulion::bridge
