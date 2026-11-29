#pragma once
// A terminal of a project's thread on another computer (docs/CODE-TERMINAL.md "From another
// device", docs/CLI.md "Code mode's projects"): `brulion-cli acp serve --projects` runs the user's
// shell on a pseudo-terminal in the project's folder (or the thread's worktree) for the device that
// asked, which shows it as one of its own. The host's API (acp/remote.h's, with the feature
// TerminalFeature in `info`):
//
//   POST   projects/<id>/terminals {worktree?, thread?, columns?, rows?} → {terminal} — the shell
//          started there (`projects/scratch/terminals {thread}`: in a thread without a project's
//          folder there, acp/codehost.h ScratchProject — no --projects needed)
//   POST   terminals/<t>/input {data}            → 204 — bytes for the program (base64)
//   POST   terminals/<t>/resize {columns, rows}  → 204
//   GET    terminals/<t>/output?from=N&wait=S    → {from, data, next, exited, exitCode} — its output
//          from offset N (base64; `from` later than N: the host kept no more of it), at once or within
//          S seconds (a long poll); `exited` once the program ended and every byte was read
//   DELETE terminals/<t>                          → 204 — the program hung up on and the terminal gone
//
// A terminal is the device's that opened it (another one's: 404). The host is
// src/cli/acpterminals.h; the device's side RemoteTerminal, over sync::HttpTransport:
//
//   RemoteTerminal t(&transport, base, token);
//   connect(&t, &RemoteTerminal::dataReceived, terminal, &term::Terminal::feed);
//   t.start(u"zolw"_s, RemoteTerminalOpen{worktree, 80, 24});   // → started(), or failed(why)
//   t.write("ls\r");  t.resize(100, 30);  t.stop();
#include "acp/remote.h"
#include "sync/http.h"

#include <QByteArray>
#include <QJsonObject>
#include <QLatin1StringView>
#include <QList>
#include <QObject>
#include <QString>
#include <QUrl>

#include <functional>
#include <memory>
#include <optional>

namespace brulion::acp {

/// What `info` names when the host runs terminals of its projects for a device (an older one: not).
inline constexpr QLatin1StringView TerminalFeature{"terminal"};
inline constexpr int MaxTerminalColumns = 1000;
inline constexpr int MaxTerminalRows = 500;
/// The bytes of input one request carries at most (a paste larger than that: several).
inline constexpr qsizetype MaxTerminalInputBytes = 64 * 1024;
/// The output the host keeps of a terminal, and gives in one answer at most.
inline constexpr qsizetype TerminalBacklogBytes = 1024 * 1024;
inline constexpr qsizetype MaxTerminalAnswerBytes = 256 * 1024;
/// The terminals a device may have open on a host at once.
inline constexpr int MaxTerminalsPerDevice = 8;

/// A terminal's grid.
struct TerminalSize {
    int columns = 80;
    int rows = 24;
    QJsonObject toJson() const;
    /// nullopt: a number missing, not whole, or outside 1…MaxTerminalColumns / MaxTerminalRows.
    static std::optional<TerminalSize> fromJson(const QJsonObject &o);
    friend bool operator==(const TerminalSize &, const TerminalSize &) = default;
};

/// POST projects/<id>/terminals.
struct RemoteTerminalOpen {
    QString worktree; ///< the thread's worktree on the host ("" the project's folder)
    int columns = 80;
    int rows = 24;
    QString thread{}; ///< a thread without a project: its folder's name there (CodeSession::thread)
    QJsonObject toJson() const;
    /// nullopt: a worktree or thread that is no string, a size given that TerminalSize refuses (none:
    /// 80 × 24).
    static std::optional<RemoteTerminalOpen> fromJson(const QJsonObject &o);
    friend bool operator==(const RemoteTerminalOpen &, const RemoteTerminalOpen &) = default;
};

/// A terminal's output as the host keeps it: its last `limit` bytes, at offsets counted from its
/// first byte (a reader asks from where it is; one behind the window gets it from its start).
class TerminalBacklog {
public:
    explicit TerminalBacklog(qsizetype limit = TerminalBacklogBytes) : m_limit(limit) { }
    void append(const QByteArray &bytes);
    /// The offset of the oldest byte kept, and of the next one to come.
    qint64 start() const { return m_start; }
    qint64 end() const { return m_start + m_bytes.size(); }
    struct Slice {
        qint64 from = 0; ///< where `data` starts (later than asked: the bytes between are gone)
        QByteArray data;
        qint64 next = 0; ///< where the next read starts
    };
    /// At most `max` bytes from `from` (clamped to what is kept).
    Slice since(qint64 from, qsizetype max) const;

private:
    qsizetype m_limit;
    qint64 m_start = 0;
    QByteArray m_bytes;
};

/// A terminal on the host, from the device: its output read with a long poll from where the last
/// read ended, input sent in order (in pieces of MaxTerminalInputBytes), the latest size sent. A
/// host unreachable for a while is tried again (1, 2, 5, 10 s …) for `unreachableMs()`.
class RemoteTerminal : public QObject {
    Q_OBJECT

public:
    RemoteTerminal(sync::HttpTransport *transport, const QUrl &base, const QString &token, QObject *parent = nullptr);
    ~RemoteTerminal() override;

    /// Opens a terminal of `project` (the host's id) at `open`'s worktree and size.
    void start(const QString &project, const RemoteTerminalOpen &open);
    /// Bytes for the program; false when none runs (not started, ended, stopped).
    bool write(const QByteArray &bytes);
    void resize(int columns, int rows);
    /// Hangs up on the program there (DELETE); nothing more is heard.
    void stop();
    bool isRunning() const { return !m_id.isEmpty() && !m_over; }
    QString id() const { return m_id; }

    void setUnreachableMs(qint64 ms) { m_unreachableMs = ms; }
    qint64 unreachableMs() const { return m_unreachableMs; }
    /// The waits between tries after a failure (default 1, 2, 5, 10, 30 s; the last one repeats;
    /// none: 1 s).
    void setRetryDelays(const QList<int> &ms) { m_retryDelays = ms.isEmpty() ? QList<int>{1000} : ms; }
    /// How long an output request waits on the host (seconds; default 25).
    void setWaitSeconds(int seconds) { m_waitSeconds = seconds; }

Q_SIGNALS:
    void started();
    void dataReceived(const QByteArray &bytes);
    /// The program ended there (every byte of its output received before).
    void finished(int exitCode);
    /// It did not start, or it is lost (the device unpaired, the terminal gone, the host
    /// unreachable too long): the reason in words (English, the host's message where it gave one)
    /// and the host's error code ("not_found": a host without terminals, an older one).
    void failed(const QString &why, const QString &code);

private:
    sync::HttpRequest request(const QByteArray &method, const QString &endpoint, const QJsonObject *body) const;
    /// A POST of `endpoint`; `done` with the host's error (none: fine) unless it ended meanwhile.
    void post(const QString &endpoint, const QJsonObject &body, std::function<void(const RemoteError &error)> done);
    void poll();
    /// An answer of the output's poll: its bytes, then the end or the next poll.
    void received(const QJsonObject &output);
    void flush();
    void sendSize();
    void lost(const QString &why, const QString &code = QString());
    /// A try that failed: again after a while, or lost() when the host was away too long.
    void retry(const RemoteError &error, void (RemoteTerminal::*again)());

    sync::HttpTransport *m_transport;
    QUrl m_base;
    QString m_token;
    QString m_id;
    bool m_asked = false; ///< start() was called
    bool m_over = false;
    qint64 m_next = 0;
    int m_waitSeconds = 25;
    QList<QByteArray> m_input;
    bool m_sending = false;
    std::optional<TerminalSize> m_size;
    bool m_sizing = false;
    qint64 m_unreachableMs = 15 * 60 * 1000;
    std::optional<qint64> m_failingSince; ///< since when tries fail (none: the last one did not)
    int m_failures = 0;
    QList<int> m_retryDelays{1000, 2000, 5000, 10000, 30000};
    /// Living while the object does: callbacks that come after it is gone do nothing.
    std::shared_ptr<bool> m_alive = std::make_shared<bool>(true);
};

} // namespace brulion::acp
