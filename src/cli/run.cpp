// brulion::cli::run — the program: Qt application object, arguments, one command, output.
#include "cli.h"
#include "bridge/runtime.h"
#include "cli_p.h"
#include "clip_p.h"
#include "clipper/nativehost.h"
#include "dates/languages.h"
#include "profile.h" // the app's names (BRULION_PROFILE)

#include <QCoreApplication>
#include <QFileInfo>
#include <QJsonDocument>
#include <QLocale>
#include <QScopeGuard>
#include <QTranslator>

#include <atomic>
#include <cstdio>

#ifdef Q_OS_WIN
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#include <shellapi.h>
#else
#include <unistd.h>
#endif

using namespace Qt::StringLiterals;

namespace brulion::cli {

namespace {

std::atomic_bool g_verbose{false};

/// Is the stream a terminal (and not a pipe or a file)?
bool isTerminal(FILE *stream)
{
#ifdef Q_OS_WIN
    return _isatty(_fileno(stream)) != 0;
#else
    return isatty(fileno(stream)) != 0;
#endif
}

/// `text` to a stream: every byte to a pipe or a file, to a terminal without the control
/// characters a note's text or a file's name may carry (forTerminal()).
void writeTo(FILE *stream, const QString &text)
{
    const QByteArray bytes = (isTerminal(stream) ? forTerminal(text) : text).toUtf8();
    std::fwrite(bytes.constData(), 1, size_t(bytes.size()), stream);
    std::fflush(stream);
}

/// Qt's messages (the vault's log lines …) go to standard error with -v only: standard output is
/// the JSON, standard error stays quiet for agents.
void messageHandler(QtMsgType type, const QMessageLogContext &, const QString &message)
{
    if (!g_verbose && type != QtFatalMsg)
        return;
    writeTo(stderr, message + u'\n');
}

void print(const QString &text)
{
    writeTo(stdout, text);
}

/// The arguments after the program's name. Linux: argv, read as UTF-8 whatever the locale (LANG=C
/// must not mangle "żółw"). Windows: argv is in the ANSI code page, which lacks letters such as "ż"
/// on most systems, so the command line comes from the system as UTF-16; `brulion cli …` passes
/// argv from "cli" on, which the count tells.
QStringList commandLineArguments(int argc, char **argv)
{
#ifdef Q_OS_WIN
    int count = 0;
    if (LPWSTR *wide = ::CommandLineToArgvW(::GetCommandLineW(), &count)) {
        QStringList all;
        for (int i = 0; i < count; ++i)
            all.append(QString::fromWCharArray(wide[i]));
        ::LocalFree(wide);
        if (argc > 0 && count >= argc)
            return all.mid(count - argc + 1);
    }
#endif
    QStringList arguments;
    for (int i = 1; i < argc; ++i)
        arguments.append(QString::fromUtf8(argv[i]));
    return arguments;
}

} // namespace

QString messageLanguage()
{
    // The first of the system's languages the app speaks (C: English).
    for (const QStringList languages = QLocale::system().uiLanguages(); const QString &name : languages) {
        if (QLocale(name).language() == QLocale::C)
            return u"en"_s;
        if (const std::optional<dates::UiLocale> locale = dates::uiLocaleFor(name))
            return dates::languageCode(*locale);
    }
    return u"en"_s;
}

int run(int argc, char **argv)
{
    const QStringList arguments = commandLineArguments(argc, argv);
#ifdef Q_OS_WIN
    // Bytes in and out as on Linux: no CRLF for LF and no end of input at Ctrl+Z (the C runtime's
    // text mode); UTF-8 also in a console window, set back to its code page at the end.
    // (A GUI program's streams may be closed: _fileno() < 0, which _setmode() must not get.)
    for (FILE *stream : {stdin, stdout, stderr}) {
        if (const int fd = _fileno(stream); fd >= 0)
            _setmode(fd, _O_BINARY);
    }
    const UINT consoleCodePage = ::GetConsoleOutputCP();
    if (consoleCodePage != 0)
        ::SetConsoleOutputCP(CP_UTF8);
    const auto restoreCodePage = qScopeGuard([consoleCodePage] {
        if (consoleCodePage != 0)
            ::SetConsoleOutputCP(consoleCodePage);
    });
#endif
    const QString programPath = argc > 0 ? QString::fromUtf8(argv[0]) : u"brulion-cli"_s;
    // `brulion cli …` hands over argv starting at "cli".
    const QString program = QFileInfo(programPath).fileName() == u"cli" ? u"brulion cli"_s : u"brulion-cli"_s;

    qInstallMessageHandler(messageHandler);
    static char fallbackName[] = "brulion-cli";
    static int qtArgc = 1;
    static char *qtArgv[] = {argc > 0 ? argv[0] : fallbackName, nullptr};
    QCoreApplication app(qtArgc, qtArgv);
    QCoreApplication::setApplicationVersion(QStringLiteral(BRULION_VERSION));
    // The Rust half (docs/RUST.md): its log records through the handler above, tr! through the
    // translator below.
    brulion::bridge::installRust();
    // Messages for people in the system's language (docs/CLI.md "Language"): the app's catalogue
    // (:/i18n/brulion_<lang>.qm, in brulion-cli and in the app's binary alike; English loads the
    // English plural forms).
    QTranslator translator;
    const auto useLanguage = [&translator](const QString &language) {
        QCoreApplication::removeTranslator(&translator);
        if (translator.load(u":/i18n/brulion_"_s + language + u".qm"_s))
            QCoreApplication::installTranslator(&translator);
    };
    useLanguage(messageLanguage());

    // A browser starting the Web Clipper's host (docs/CLIPPER.md): native messaging on standard input
    // and output, in English (its client is the extension, which shows its own texts).
    if (clipper::isNativeMessagingLaunch(arguments)) {
        useLanguage(u"en"_s);
        Context host;
        host.program = program;
        return serveClipHost(host);
    }

    const Invocation inv = parseArguments(arguments);
    // The app's names: the same settings file, app data (History, LocalStore) and socket — also
    // for a separate profile (--profile, else BRULION_PROFILE: src/ipc/profile.h).
    if (!inv.error && !inv.globals.profile.isEmpty())
        qputenv("BRULION_PROFILE", inv.globals.profile.toUtf8());
    brulion::ipc::applyAppNames();
    g_verbose = inv.globals.verbose;
    Context ctx;
    ctx.globals = inv.globals;
    ctx.program = program;
    const auto output = [&](const Command *command, const Result &result) {
        if (result.raw) {
            print(result.text);
        } else if (ctx.globals.format == u"text") {
            print(renderText(command, result));
        } else {
            const QJsonDocument doc(envelope(ctx, command, result));
            print(QString::fromUtf8(
                    doc.toJson(ctx.globals.compact ? QJsonDocument::Compact : QJsonDocument::Indented)));
            if (ctx.globals.compact)
                print(u"\n"_s);
        }
        return exitCode(result);
    };
    if (inv.globals.help && !inv.error) {
        Result help;
        help.text = helpText(program, inv.command);
        help.raw = true;
        return output(inv.command, help);
    }
    if (inv.error) {
        Result failed;
        failed.error = inv.error;
        return output(inv.command, failed);
    }
    if (inv.command->id == u"mcp") {
        // The MCP server speaks English, whatever the system: its client is a program (an AI
        // agent), and its tool descriptions are English too.
        useLanguage(u"en"_s);
        return serveMcp(ctx, inv.globals.readOnly || inv.args.value(u"readOnly"_s).toBool(),
                        inv.globals.allowDestructive || inv.args.value(u"allowDestructive"_s).toBool(),
                        inv.args.value(u"appControl"_s).toBool(), inv.args.value(u"appChat"_s).toBool(),
                        inv.args.value(u"noNotes"_s).toBool());
    }
    if (inv.command->id == u"mcp.serve") {
        // The remote server, English for its clients like `mcp` (its log is English too).
        useLanguage(u"en"_s);
        return serveRemoteMcp(ctx, *inv.command, inv.args, output);
    }
    if (inv.command->id == u"acp.serve") {
        // English for its clients and its log, as `mcp serve`.
        useLanguage(u"en"_s);
        return serveAcpHost(ctx, *inv.command, inv.args, output);
    }
    if (inv.command->id == u"app.hooks.serve") {
        // English for its clients and its log, as the other servers.
        useLanguage(u"en"_s);
        return serveAppHooks(ctx, *inv.command, inv.args, output);
    }
    if (inv.command->id == u"acp.agent") {
        // The editor shows what it says to the user (the assistant's questions, its failures): the
        // system's language, as other commands for people (the assistant's own follows the app's).
        return serveAcpAgent(ctx, *inv.command, inv.args, output);
    }
    if (inv.command->id == u"clip.host") {
        useLanguage(u"en"_s);
        return serveClipHost(ctx);
    }
    return output(inv.command, execute(ctx, *inv.command, inv.args));
}

bool isNativeMessagingLaunch(int argc, char **argv)
{
    return clipper::isNativeMessagingLaunch(commandLineArguments(argc, argv));
}

} // namespace brulion::cli
