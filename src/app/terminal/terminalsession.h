// TerminalSession — one terminal of the Code mode's terminal panel (docs/CODE-TERMINAL.md): a
// program on a pseudo-terminal (platform::Pty) and the emulator its output goes through
// (term::Terminal: the screen, the scrollback, the modes). TerminalView shows it and sends it keys.
//
//   TerminalSession { id: shell; folder: "/home/me/project" }              // the user's shell
//   TerminalSession { folder: root.folder; command: "npm test"; label: qsTr("Tests") }
//   shell.start(); shell.paste(text); shell.stop()
//
// `command` empty: the user's shell ($SHELL, else the account's, else /bin/sh) as an interactive,
// non-login shell. Otherwise the command runs through that shell as `$SHELL -lc command` — the shell
// is the program, never a shell string of our own — and the session ends with it. start() after the
// end runs it again on a clean screen. The child inherits the app's environment (with the pty's
// TERM; pty.h) minus the AppImage runtime's own variables. Windows: the shell is PowerShell 7,
// Windows PowerShell or cmd.exe (Pty::userShell()), each running a command its own way
// (shelllaunch.h), exit codes are the process's, and a tab's label comes before the console's title.
// Where there is no pty (`available` false: Android, the browser, Windows before 10 1809) start()
// does nothing.
//
// `busy`: a program runs in it — a job of the shell's in the terminal's foreground (`npm run dev`,
// `vim`; Pty::hasForegroundJob()), or the session's own command. Looked at a moment after output
// and input, and every two seconds while one runs. `activity` / `bellRung`: output came, or
// the program rang the bell, while no view showed the session (TerminalView says when it does:
// setShown()); both go when one shows it again. What a program prints in its first half second
// (a shell's prompt: a tab opened or brought back without being shown) is no activity.
//
// Remote (setRemote(), a thread of another computer's project: docs/CODE-TERMINAL.md "From another
// device"): the shell runs on that computer, in the thread's folder there, through its `acp serve`
// (acp::RemoteTerminal); a command is typed into it. Busy only with a command of its own.
#pragma once

#include "term/terminal.h"

#include <QElapsedTimer>
#include <QObject>
#include <QString>
#include <QTimer>
#include <QUrl>

#include <memory>

namespace brulion::platform {
class Pty;
}
namespace brulion::sync {
class HttpTransport;
}
namespace brulion::acp {
class RemoteTerminal;
}

namespace brulion::terminal {

/// Where a remote session's shell runs: the computer's `acp serve` (its address, this device's
/// token there), the project's id there, the thread's worktree ("" the project's folder), the
/// computer's name for the tab.
struct RemotePlace {
    std::shared_ptr<sync::HttpTransport> transport;
    QUrl base;
    QString token;
    QString project;
    QString worktree;
    QString host;
    QString thread{}; ///< a thread without a project there: its folder's name (project "scratch")
};

class TerminalSession : public QObject {
    Q_OBJECT
    /// The working directory the program starts in ("": the home folder).
    Q_PROPERTY(QString folder READ folder WRITE setFolder NOTIFY folderChanged FINAL)
    /// What runs: "" the user's shell, else a command line for it.
    Q_PROPERTY(QString command READ command WRITE setCommand NOTIFY commandChanged FINAL)
    /// A name for the tab when the program sets no title (the panel's run(command, label)).
    Q_PROPERTY(QString label READ label WRITE setLabel NOTIFY labelChanged FINAL)
    /// The program's title (OSC 0 / 2), else `label`, else the command, else the shell's name.
    Q_PROPERTY(QString title READ title NOTIFY titleChanged FINAL)
    /// The directory the shell reported last (OSC 7), "" when it says nothing.
    Q_PROPERTY(QString workingDirectory READ workingDirectory NOTIFY workingDirectoryChanged FINAL)
    Q_PROPERTY(bool running READ isRunning NOTIFY runningChanged FINAL)
    /// It ran and ended (the panel's "Process exited with code N" and its Restart).
    Q_PROPERTY(bool hasExited READ hasExited NOTIFY runningChanged FINAL)
    /// The exit code; 128 + the signal's number when a signal ended it (Windows: the process's own,
    /// an NTSTATUS negative); -1 before it ended.
    Q_PROPERTY(int exitCode READ exitCode NOTIFY runningChanged FINAL)
    /// Why the last start() failed ("" when it did not).
    Q_PROPERTY(QString errorString READ errorString NOTIFY errorStringChanged FINAL)
    /// Whether this device can run a terminal at all (platform::Pty::available()).
    Q_PROPERTY(bool available READ available CONSTANT FINAL)
    Q_PROPERTY(int columns READ columns NOTIFY sizeChanged FINAL)
    Q_PROPERTY(int rows READ rows NOTIFY sizeChanged FINAL)
    /// A program runs in it: a job of the shell's in the foreground, or the session's command.
    Q_PROPERTY(bool busy READ isBusy NOTIFY busyChanged FINAL)
    /// Output came while no view showed it (cleared when one does).
    Q_PROPERTY(bool activity READ hasActivity NOTIFY marksChanged FINAL)
    /// The program rang the bell while no view showed it (cleared when one does).
    Q_PROPERTY(bool bellRung READ bellRung NOTIFY marksChanged FINAL)
    /// Where relative paths in its output are: the foreground program's directory (Linux), else
    /// the one the shell reported (OSC 7), else `folder`, else the home folder.
    Q_PROPERTY(QString currentDirectory READ currentDirectory NOTIFY workingDirectoryChanged FINAL)

public:
    explicit TerminalSession(QObject *parent = nullptr);
    ~TerminalSession() override;

    QString folder() const { return m_folder; }
    void setFolder(const QString &folder);
    QString command() const { return m_command; }
    void setCommand(const QString &command);
    QString label() const { return m_label; }
    void setLabel(const QString &label);
    QString title() const;
    QString workingDirectory() const { return m_terminal.workingDirectory(); }
    bool isRunning() const { return m_running; }
    bool hasExited() const { return m_exited; }
    int exitCode() const { return m_exitCode; }
    QString errorString() const { return m_error; }
    static bool available();
    int columns() const { return m_terminal.screen().columns(); }
    int rows() const { return m_terminal.screen().rows(); }
    bool isBusy() const { return m_busy; }
    bool hasActivity() const { return m_activity; }
    bool bellRung() const { return m_bellRung; }
    QString currentDirectory() const;
    /// A view shows the session now (`shown`) or no longer: the marks go while one does.
    /// Counted: two views may show it for a moment (one leaving, one arriving).
    void setShown(bool shown);
    bool isShown() const { return m_shownBy > 0; }

    /// Starts the program (again, on a clean screen, after it ended). False when it cannot start
    /// (errorString says why) or there is no terminal here; true when it runs already.
    Q_INVOKABLE bool start();
    /// Hangs up on the program (SIGHUP to it and its jobs, SIGKILL a little later).
    Q_INVOKABLE void stop();
    /// `text` for the program as it is (UTF-8): what a script types.
    Q_INVOKABLE void write(const QString &text);
    /// `text` as a paste: line breaks as Enter, control characters dropped, between the bracketed
    /// paste marks when the program asked for them.
    Q_INVOKABLE void paste(const QString &text);
    /// The grid's size (TerminalView sets it from its own): the screen and the pty.
    Q_INVOKABLE void resize(int columns, int rows);
    /// The user's "Clear": the scrollback and the screen above the cursor's row go
    /// (term::Screen::clearKeepingCursorLine; a full-screen program's screen stays).
    Q_INVOKABLE void clear();
    /// Whether a program runs, looked at now (busy follows).
    Q_INVOKABLE void checkBusy();

    /// `text` typed into the program once it printed something (its prompt: the line editor reads
    /// it then, its echo after the prompt) — a restored tab's command, waiting for Enter; one of
    /// several lines is not typed (its line breaks would run it).
    void typeWhenReady(const QString &text);
    /// What typeWhenReady() typed (a restored tab's command: kept in its layout again).
    QString typedCommand() const { return m_typedCommand; }
    /// Raw input bytes (keys already encoded by term::encodeKey()).
    void writeBytes(const QByteArray &bytes);
    /// The shell on another computer (before start()): RemotePlace.
    void setRemote(const RemotePlace &place);
    bool isRemote() const { return m_remote != nullptr; }
    /// It can start here: a pty, or remote.
    bool canStart() const { return isRemote() || available(); }
    term::Terminal &terminal() { return m_terminal; }
    const term::Terminal &terminal() const { return m_terminal; }
    /// The program's command line as started ("" before).
    QStringList commandLine() const { return m_commandLine; }

Q_SIGNALS:
    void folderChanged();
    void commandChanged();
    void labelChanged();
    void titleChanged();
    void workingDirectoryChanged();
    void runningChanged();
    void errorStringChanged();
    void sizeChanged();
    /// The program rang the bell.
    void bell();
    void started();
    /// The program ended: exitCode as the property says.
    void exited(int exitCode);
    /// Output changed the screen (term::Screen's dirty rows say where).
    void contentChanged();
    /// The input modes changed (term::InputModes: cursor keys, mouse, bracketed paste).
    void modesChanged();
    void busyChanged();
    void marksChanged();
    /// clear() emptied the screen and the scrollback (views drop their selection and matches).
    void cleared();

private:
    void onData(const QByteArray &data);
    void onFinished(int exitCode, bool crashed);
    void onBell();
    void setError(const QString &error);
    void setBusy(bool busy);
    void setMarks(bool activity, bool bell);
    void checkBusySoon();
    QString programName() const;
    bool startRemote();

    term::Terminal m_terminal;
    platform::Pty *m_pty = nullptr;
    std::unique_ptr<RemotePlace> m_remote;
    acp::RemoteTerminal *m_remoteTerminal = nullptr; // (a child, while one runs)
    QString m_folder;
    QString m_command;
    QString m_label;
    QString m_error;
    QStringList m_commandLine;
    bool m_running = false;
    bool m_exited = false;
    int m_exitCode = -1;
    bool m_busy = false;
    bool m_activity = false;
    bool m_bellRung = false;
    int m_shownBy = 0;
    QElapsedTimer m_startedAt;
    QString m_typeWhenReady;
    QString m_typedCommand;
    QTimer m_busySoon; // a moment after output or input
    QTimer m_busyPoll; // while a program runs
};

} // namespace brulion::terminal
