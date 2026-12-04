#include "bridge/host.h"

#include "bridge/hostffi.h"
#include "bridge/qstring.h"
#include "brulion-bridge/host.rs.h"

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QMutex>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QPointer>
#include <QUrl>
#if QT_CONFIG(process)
#include <QProcess>
#include <QProcessEnvironment>
#endif

#include <atomic>
#include <memory>
#include <optional>
#include <unordered_map>

using namespace Qt::StringLiterals;

namespace brulion::bridge {

namespace {

QMutex clockMutex;
std::function<QDateTime()> clockOverride;

template<typename T>
using Held = std::shared_ptr<std::optional<rust::Box<T>>>;

template<typename T>
Held<T> hold(rust::Box<T> box)
{
    return std::make_shared<std::optional<rust::Box<T>>>(std::move(box));
}

/// The host's side of requests and processes: lives on the QCoreApplication's thread, where
/// everything it holds is touched.
class QtHost : public QObject {
public:
    static QtHost &instance()
    {
        static QtHost *host = [] {
            auto *made = new QtHost;
            if (QCoreApplication *app = QCoreApplication::instance())
                made->moveToThread(app->thread());
            return made;
        }();
        return *host;
    }

    std::uint64_t sendHttp(rs::host::HostHttpRequest request, rust::Box<rs::host::HostHttpCallback> callback)
    {
        const std::uint64_t id = m_next++;
        post([this, id, request = std::move(request), held = hold(std::move(callback))] {
            startHttp(id, request, std::move(**held));
        });
        return id;
    }

    void cancelHttp(std::uint64_t id)
    {
        post([this, id] {
            const auto it = m_http.find(id);
            if (it == m_http.end())
                return;
            it->second.cancelled = true;
            if (it->second.reply)
                it->second.reply->abort(); // finished() follows, and delivers Cancelled
        });
    }

    std::uint64_t spawn(rs::host::HostCommand command, rust::Box<rs::host::HostProcessCallback> callback)
    {
        const std::uint64_t id = m_next++;
        post([this, id, command = std::move(command), held = hold(std::move(callback))] {
            startProcess(id, command, std::move(**held));
        });
        return id;
    }

    void kill(std::uint64_t id)
    {
#if QT_CONFIG(process)
        post([this, id] {
            const auto it = m_processes.find(id);
            if (it != m_processes.end() && it->second.process)
                it->second.process->kill();
        });
#else
        Q_UNUSED(id)
#endif
    }

private:
    struct PendingHttp {
        std::optional<rust::Box<rs::host::HostHttpCallback>> callback;
        QPointer<QNetworkReply> reply;
        bool cancelled = false;
    };

    template<typename F>
    void post(F &&work)
    {
        // Always queued, also from the host's own thread: a callback never runs inside the call
        // that started or cancelled its work.
        QMetaObject::invokeMethod(this, std::forward<F>(work), Qt::QueuedConnection);
    }

    static rs::host::HostHttpResponse failure(rs::host::HostHttpOutcome outcome, const QString &message = {})
    {
        rs::host::HostHttpResponse response;
        response.outcome = outcome;
        response.status = 0;
        response.error = toRustString(message);
        return response;
    }

    void startHttp(std::uint64_t id, const rs::host::HostHttpRequest &request,
                   rust::Box<rs::host::HostHttpCallback> callback)
    {
        PendingHttp &pending = m_http[id];
        pending.callback.emplace(std::move(callback));
        if (pending.cancelled) { // cancelled before it started
            finishHttp(id, failure(rs::host::HostHttpOutcome::Cancelled));
            return;
        }
        const QUrl url(toQString(request.url), QUrl::StrictMode);
        if (!url.isValid()) {
            finishHttp(id,
                       failure(rs::host::HostHttpOutcome::Network, u"Invalid URL: %1"_s.arg(toQString(request.url))));
            return;
        }
        if (!m_network)
            m_network = new QNetworkAccessManager(this);
        QNetworkRequest qrequest(url);
        for (const rs::host::HostHeader &header : request.headers)
            qrequest.setRawHeader(QByteArray(header.name.data(), qsizetype(header.name.size())),
                                  QByteArray(header.value.data(), qsizetype(header.value.size())));
        if (request.timeout_ms > 0)
            qrequest.setTransferTimeout(int(request.timeout_ms));
        const QByteArray method(request.method.data(), qsizetype(request.method.size()));
        const QByteArray body = toQByteArray(request.body);
        QNetworkReply *reply = m_network->sendCustomRequest(qrequest, method, body);
        pending.reply = reply;
        connect(reply, &QNetworkReply::finished, this, [this, id, reply] {
            reply->deleteLater();
            const auto it = m_http.find(id);
            if (it == m_http.end())
                return;
            const QVariant status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute);
            if (it->second.cancelled) {
                finishHttp(id, failure(rs::host::HostHttpOutcome::Cancelled));
            } else if (status.isValid() && status.toInt() > 0) {
                // A response, whatever its status (a 404 is no network error).
                rs::host::HostHttpResponse response;
                response.outcome = rs::host::HostHttpOutcome::Response;
                response.status = static_cast<std::uint16_t>(status.toInt());
                for (const auto &[name, value] : reply->rawHeaderPairs())
                    response.headers.push_back(rs::host::HostHeader{toRustString(QString::fromLatin1(name)),
                                                                    toRustString(QString::fromUtf8(value))});
                response.body = toRustVec(reply->readAll());
                finishHttp(id, std::move(response));
            } else if (reply->error() == QNetworkReply::OperationCanceledError
                       || reply->error() == QNetworkReply::TimeoutError) {
                // Not cancelled by us: the transfer timeout gave up.
                finishHttp(id, failure(rs::host::HostHttpOutcome::Timeout));
            } else {
                finishHttp(id, failure(rs::host::HostHttpOutcome::Network, reply->errorString()));
            }
        });
    }

    void finishHttp(std::uint64_t id, rs::host::HostHttpResponse response)
    {
        const auto it = m_http.find(id);
        if (it == m_http.end())
            return;
        std::optional<rust::Box<rs::host::HostHttpCallback>> callback = std::move(it->second.callback);
        m_http.erase(it);
        if (callback)
            rs::host::http_finished(std::move(*callback), std::move(response));
    }

    void startProcess(std::uint64_t id, const rs::host::HostCommand &command,
                      rust::Box<rs::host::HostProcessCallback> callback)
    {
#if QT_CONFIG(process)
        PendingProcess &pending = m_processes[id];
        pending.callback.emplace(std::move(callback));
        auto *process = new QProcess(this);
        pending.process = process;
        if (!command.working_dir.empty())
            process->setWorkingDirectory(toQString(command.working_dir));
        if (!command.env.empty()) {
            QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
            for (const rs::host::HostEnv &variable : command.env) {
                if (variable.unset)
                    env.remove(toQString(variable.name));
                else
                    env.insert(toQString(variable.name), toQString(variable.value));
            }
            process->setProcessEnvironment(env);
        }
        QStringList args;
        for (const rust::String &arg : command.args)
            args.append(toQString(arg));
        const QByteArray input = toQByteArray(command.input);
        connect(process, &QProcess::started, process, [process, input] {
            if (!input.isEmpty())
                process->write(input);
            process->closeWriteChannel();
        });
        connect(process, &QProcess::finished, this, [this, id, process](int code, QProcess::ExitStatus status) {
            rs::host::HostOutput output;
            output.exit = status == QProcess::NormalExit ? rs::host::HostExit::Code : rs::host::HostExit::Crashed;
            output.code = status == QProcess::NormalExit ? code : 0;
            output.output = toRustVec(process->readAllStandardOutput());
            output.errors = toRustVec(process->readAllStandardError());
            finishProcess(id, std::move(output));
            process->deleteLater();
        });
        connect(process, &QProcess::errorOccurred, this, [this, id, process](QProcess::ProcessError error) {
            if (error != QProcess::FailedToStart)
                return; // a crash or a kill: finished() follows
            rs::host::HostOutput output;
            output.exit = rs::host::HostExit::FailedToStart;
            output.code = 0;
            output.error = toRustString(process->errorString());
            finishProcess(id, std::move(output));
            process->deleteLater();
        });
        process->start(toQString(command.program), args);
#else
        Q_UNUSED(command)
        rs::host::HostOutput output;
        output.exit = rs::host::HostExit::FailedToStart;
        output.code = 0;
        output.error = toRustString(u"No processes in this build"_s);
        Q_UNUSED(id)
        rs::host::process_finished(std::move(callback), std::move(output));
#endif
    }

#if QT_CONFIG(process)
    struct PendingProcess {
        std::optional<rust::Box<rs::host::HostProcessCallback>> callback;
        QPointer<QProcess> process;
    };

    void finishProcess(std::uint64_t id, rs::host::HostOutput output)
    {
        const auto it = m_processes.find(id);
        if (it == m_processes.end())
            return;
        std::optional<rust::Box<rs::host::HostProcessCallback>> callback = std::move(it->second.callback);
        m_processes.erase(it);
        if (callback)
            rs::host::process_finished(std::move(*callback), std::move(output));
    }

    std::unordered_map<std::uint64_t, PendingProcess> m_processes;
#endif

    std::atomic<std::uint64_t> m_next{1};
    std::unordered_map<std::uint64_t, PendingHttp> m_http;
    QNetworkAccessManager *m_network = nullptr;
};

} // namespace

void setHostClock(std::function<QDateTime()> now)
{
    const QMutexLocker locker(&clockMutex);
    clockOverride = std::move(now);
}

HostProbe &HostProbe::instance()
{
    static HostProbe *probe = new HostProbe;
    return *probe;
}

} // namespace brulion::bridge

namespace brulion::rs::host {

HostClockReading clock_read()
{
    static const QElapsedTimer monotonic = [] {
        QElapsedTimer timer;
        timer.start();
        return timer;
    }();
    QDateTime now;
    {
        const QMutexLocker locker(&bridge::clockMutex);
        if (bridge::clockOverride)
            now = bridge::clockOverride();
    }
    if (!now.isValid())
        now = QDateTime::currentDateTime();
    const QDate date = now.date();
    const QTime time = now.time();
    HostClockReading reading;
    reading.year = date.year();
    reading.month = static_cast<std::uint8_t>(date.month());
    reading.day = static_cast<std::uint8_t>(date.day());
    reading.hour = static_cast<std::uint8_t>(time.hour());
    reading.minute = static_cast<std::uint8_t>(time.minute());
    reading.second = static_cast<std::uint8_t>(time.second());
    reading.millisecond = static_cast<std::uint16_t>(time.msec());
    reading.utc_ms = now.toMSecsSinceEpoch();
    reading.monotonic_ms = static_cast<std::uint64_t>(monotonic.elapsed());
    return reading;
}

std::uint64_t http_send(HostHttpRequest request, rust::Box<HostHttpCallback> callback)
{
    return bridge::QtHost::instance().sendHttp(std::move(request), std::move(callback));
}

void http_cancel(std::uint64_t id)
{
    bridge::QtHost::instance().cancelHttp(id);
}

std::uint64_t process_spawn(HostCommand command, rust::Box<HostProcessCallback> callback)
{
    return bridge::QtHost::instance().spawn(std::move(command), std::move(callback));
}

void process_kill(std::uint64_t id)
{
    bridge::QtHost::instance().kill(id);
}

void probe_http_done(std::uint64_t token, HostHttpResponse response)
{
    bridge::HttpProbeResult result;
    result.outcome = static_cast<bridge::HttpProbeResult::Outcome>(static_cast<int>(response.outcome));
    result.status = response.status;
    for (const HostHeader &header : response.headers)
        result.headers.append({bridge::toQString(header.name).toLatin1(), bridge::toQString(header.value).toUtf8()});
    result.body = bridge::toQByteArray(response.body);
    result.error = bridge::toQString(response.error);
    Q_EMIT bridge::HostProbe::instance().httpDone(token, result);
}

void probe_process_done(std::uint64_t token, HostOutput output)
{
    bridge::ProcessProbeResult result;
    result.exit = static_cast<bridge::ProcessProbeResult::Exit>(static_cast<int>(output.exit));
    result.code = output.code;
    result.stdOut = bridge::toQByteArray(output.output);
    result.stdErr = bridge::toQByteArray(output.errors);
    result.error = bridge::toQString(output.error);
    Q_EMIT bridge::HostProbe::instance().processDone(token, result);
}

} // namespace brulion::rs::host
