#include "terminalsession.h"

#include "acp/remoteterminal.h"

#include "pty.h"
#include "term/keys.h"
#ifdef Q_OS_WIN
#include "shelllaunch.h"
#endif

#include <QDir>
#include <QFileInfo>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::terminal {

namespace {

/// The AppImage runtime's variables about the app itself: a program started in the terminal is not
/// part of the AppImage.
bool appImageVariable(const QString &entry)
{
    static const QStringList names = {u"APPIMAGE="_s, u"APPDIR="_s, u"ARGV0="_s, u"OWD="_s};
    for (const QString &name : names) {
        if (entry.startsWith(name))
            return true;
    }
    return false;
}

constexpr int MaxTitleLength = 80;
/// Whether a job runs, looked at this long after output or input…
constexpr int BusyCheckDelay = 120;
/// … and this often while one runs (a job that prints nothing would end unseen otherwise).
constexpr int BusyPollInterval = 2000;
/// Output this soon after the start is no activity (a shell's first prompt).
constexpr int QuietStart = 500;

} // namespace

TerminalSession::TerminalSession(QObject *parent)
    : QObject(parent), m_terminal(80, 24, 5000), m_pty(new platform::Pty(this))
{
    connect(m_pty, &platform::Pty::dataReceived, this, &TerminalSession::onData);
    connect(m_pty, &platform::Pty::finished, this, &TerminalSession::onFinished);
    connect(&m_terminal, &term::Terminal::reply, this, &TerminalSession::writeBytes);
    connect(&m_terminal, &term::Terminal::bell, this, &TerminalSession::onBell);
    connect(&m_terminal, &term::Terminal::titleChanged, this, &TerminalSession::titleChanged);
    connect(&m_terminal, &term::Terminal::workingDirectoryChanged, this, &TerminalSession::workingDirectoryChanged);
    connect(&m_terminal, &term::Terminal::modesChanged, this, &TerminalSession::modesChanged);
    m_busySoon.setSingleShot(true);
    m_busySoon.setInterval(BusyCheckDelay);
    connect(&m_busySoon, &QTimer::timeout, this, &TerminalSession::checkBusy);
    m_busyPoll.setInterval(BusyPollInterval);
    m_busyPoll.setTimerType(Qt::VeryCoarseTimer);
    connect(&m_busyPoll, &QTimer::timeout, this, &TerminalSession::checkBusy);
}

TerminalSession::~TerminalSession()
{
    // The Pty's destructor hangs up on the program and reaps it; nothing is emitted any more (a
    // remote one's: DELETE there).
    disconnect(m_pty, nullptr, this, nullptr);
    // (Before the place's transport goes with the members: its DELETE goes through it.)
    delete m_remoteTerminal;
}

void TerminalSession::setRemote(const RemotePlace &place)
{
    m_remote = std::make_unique<RemotePlace>(place);
}

void TerminalSession::setFolder(const QString &folder)
{
    if (folder == m_folder)
        return;
    m_folder = folder;
    Q_EMIT folderChanged();
}

void TerminalSession::setCommand(const QString &command)
{
    if (command == m_command)
        return;
    m_command = command;
    Q_EMIT commandChanged();
    Q_EMIT titleChanged();
}

void TerminalSession::setLabel(const QString &label)
{
    if (label == m_label)
        return;
    m_label = label;
    Q_EMIT labelChanged();
    Q_EMIT titleChanged();
}

QString TerminalSession::programName() const
{
    if (!m_command.isEmpty()) {
        QString line = m_command.simplified();
        if (line.size() > MaxTitleLength)
            line = line.left(MaxTitleLength - 1) + QChar(0x2026);
        return line;
    }
    if (m_remote)
        return m_remote->host.isEmpty() ? tr("Terminal") : m_remote->host;
    const QString shell = platform::Pty::userShell();
#ifdef Q_OS_WIN
    return shell.isEmpty() ? tr("Terminal") : QFileInfo(shell).completeBaseName(); // "pwsh"
#else
    return shell.isEmpty() ? tr("Terminal") : QFileInfo(shell).fileName();
#endif
}

QString TerminalSession::title() const
{
#ifdef Q_OS_WIN
    // Every console has a title (ConPTY reports it; cmd.exe adds the command it runs): a tab's own
    // name comes first there.
    if (!m_label.isEmpty())
        return m_label;
#endif
    const QString own = m_terminal.title().trimmed();
    if (!own.isEmpty())
        return own;
    if (!m_label.isEmpty())
        return m_label;
    return programName();
}

QString TerminalSession::currentDirectory() const
{
    if (const QString live = m_pty->currentDirectory(); !live.isEmpty())
        return live;
    if (const QString reported = m_terminal.workingDirectory(); !reported.isEmpty())
        return reported;
    if (m_remote) // (a folder of that computer's: none here to look at)
        return m_folder;
    if (!m_folder.isEmpty() && QFileInfo(m_folder).isDir())
        return m_folder;
    return QDir::homePath();
}

void TerminalSession::setShown(bool shown)
{
    m_shownBy = std::max(0, m_shownBy + (shown ? 1 : -1));
    if (m_shownBy > 0)
        setMarks(false, false);
}

void TerminalSession::setMarks(bool activity, bool bell)
{
    if (activity == m_activity && bell == m_bellRung)
        return;
    m_activity = activity;
    m_bellRung = bell;
    Q_EMIT marksChanged();
}

void TerminalSession::onBell()
{
    if (m_shownBy == 0)
        setMarks(m_activity, true);
    Q_EMIT bell();
}

void TerminalSession::setBusy(bool busy)
{
    if (busy == m_busy)
        return;
    m_busy = busy;
    // (Idle, it becomes busy only after input or with output: no need to look in between.)
    if (busy)
        m_busyPoll.start();
    else
        m_busyPoll.stop();
    Q_EMIT busyChanged();
}

void TerminalSession::checkBusy()
{
    // The session's own command is the program (the shell may exec it: no job of its own).
    setBusy(m_running && (!m_command.isEmpty() || (!m_remote && m_pty->hasForegroundJob())));
}

void TerminalSession::checkBusySoon()
{
    if (m_running && !m_busySoon.isActive())
        m_busySoon.start();
}

void TerminalSession::clear()
{
    m_terminal.screen().clearKeepingCursorLine();
    Q_EMIT cleared();
    Q_EMIT contentChanged();
}

bool TerminalSession::available()
{
    return platform::Pty::available();
}

void TerminalSession::setError(const QString &error)
{
    if (error == m_error)
        return;
    m_error = error;
    Q_EMIT errorStringChanged();
}

bool TerminalSession::start()
{
    if (m_running)
        return true;
    if (m_remote)
        return startRemote();
    if (!available()) {
        setError(tr("There is no terminal on this device."));
        return false;
    }
    if (m_exited) {
        // Again: a new terminal, as if just opened.
        m_terminal.reset();
        Q_EMIT contentChanged();
    }
    const QString shell = platform::Pty::userShell();
    QStringList arguments;
    if (!m_command.isEmpty())
        arguments = {u"-lc"_s, m_command};
#ifdef Q_OS_WIN
    // PowerShell, cmd.exe or Git Bash, each with its own way to take a command (shelllaunch.h).
    const ShellLaunch launch = shellLaunch(shellKind(shell), m_command);
    arguments = launch.arguments;
    m_pty->setNativeArguments(launch.nativeArguments);
#endif
    QStringList environment = platform::Pty::defaultEnvironment();
    environment.removeIf(appImageVariable);
    QString error;
    const term::Screen &screen = m_terminal.screen();
    if (!m_pty->start(shell, arguments, m_folder, environment, screen.columns(), screen.rows(), &error)) {
        setError(error);
        return false;
    }
    m_commandLine = QStringList{shell} + arguments;
    if (!m_pty->nativeArguments().isEmpty())
        m_commandLine.append(m_pty->nativeArguments());
    setError(QString());
    m_running = true;
    m_exited = false;
    m_exitCode = -1;
    m_startedAt.start();
    Q_EMIT runningChanged();
    Q_EMIT titleChanged();
    Q_EMIT started();
    checkBusy();
    return true;
}

bool TerminalSession::startRemote()
{
    if (m_exited) {
        m_terminal.reset();
        Q_EMIT contentChanged();
    }
    delete m_remoteTerminal;
    m_remoteTerminal = new acp::RemoteTerminal(m_remote->transport.get(), m_remote->base, m_remote->token, this);
    acp::RemoteTerminal *remote = m_remoteTerminal;
    connect(remote, &acp::RemoteTerminal::dataReceived, this, &TerminalSession::onData);
    connect(remote, &acp::RemoteTerminal::finished, this, [this](int exitCode) { onFinished(exitCode, false); });
    connect(remote, &acp::RemoteTerminal::failed, this, [this](const QString &why, const QString &code) {
        // (An older Brulion there, or one without terminals, answers "not found".)
        setError(code == u"not_found"
                         ? tr("%1 runs no terminals for this device: update Brulion there.").arg(m_remote->host)
                         : tr("The terminal on %1 ended: %2").arg(m_remote->host, why));
        onFinished(-1, false);
    });
    const term::Screen &screen = m_terminal.screen();
    remote->start(m_remote->project,
                  acp::RemoteTerminalOpen{m_remote->worktree, screen.columns(), screen.rows(), m_remote->thread});
    if (!m_command.isEmpty())
        remote->write(m_command.toUtf8() + '\r');
    m_commandLine = QStringList{m_remote->host};
    setError(QString());
    m_running = true;
    m_exited = false;
    m_exitCode = -1;
    m_startedAt.start();
    Q_EMIT runningChanged();
    Q_EMIT titleChanged();
    Q_EMIT started();
    checkBusy();
    return true;
}

void TerminalSession::stop()
{
    if (!m_running)
        return;
    if (!m_remoteTerminal) {
        m_pty->terminate();
        return;
    }
    // (Hung up on there; nothing more comes from it.)
    m_remoteTerminal->stop();
    onFinished(-1, false);
}

void TerminalSession::write(const QString &text)
{
    writeBytes(text.toUtf8());
}

void TerminalSession::paste(const QString &text)
{
    writeBytes(term::encodePaste(text, m_terminal.modes().bracketedPaste));
}

void TerminalSession::writeBytes(const QByteArray &bytes)
{
    if (m_running && !bytes.isEmpty()) {
        if (m_remoteTerminal)
            m_remoteTerminal->write(bytes);
        else
            m_pty->write(bytes);
        checkBusySoon();
    }
}

void TerminalSession::resize(int columns, int rows)
{
    if (columns < 1 || rows < 1)
        return;
    const term::Screen &screen = m_terminal.screen();
    if (columns == screen.columns() && rows == screen.rows())
        return;
    m_terminal.resize(columns, rows);
    if (m_remoteTerminal)
        m_remoteTerminal->resize(screen.columns(), screen.rows());
    else
        m_pty->resize(screen.columns(), screen.rows());
    Q_EMIT sizeChanged();
    Q_EMIT contentChanged();
}

void TerminalSession::typeWhenReady(const QString &text)
{
    m_typedCommand = text;
    // A command of several lines is not typed: its line breaks would be Enter (it would run).
    m_typeWhenReady = text.contains(u'\n') || text.contains(u'\r') ? QString() : text;
}

void TerminalSession::onData(const QByteArray &data)
{
    m_terminal.feed(data);
    if (!m_typeWhenReady.isEmpty()) {
        // (Its line editor set the terminal up before it printed the prompt: the text is its.)
        writeBytes(term::encodeText(m_typeWhenReady));
        m_typeWhenReady.clear();
    }
    if (m_shownBy == 0 && !m_activity && (!m_startedAt.isValid() || m_startedAt.elapsed() >= QuietStart))
        setMarks(true, m_bellRung);
    checkBusySoon();
    Q_EMIT contentChanged();
}

void TerminalSession::onFinished(int exitCode, bool crashed)
{
    m_running = false;
    m_exited = true;
#ifdef Q_OS_WIN
    // (A process's own code there: an NTSTATUS — a crash, the console's close — is negative.)
    Q_UNUSED(crashed)
    m_exitCode = exitCode;
#else
    m_exitCode = crashed ? 128 + exitCode : exitCode;
#endif
    m_busyPoll.stop();
    m_busySoon.stop();
    setBusy(false);
    Q_EMIT runningChanged();
    Q_EMIT exited(m_exitCode);
}

} // namespace brulion::terminal
