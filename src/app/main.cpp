#include "appidentity.h" // Windows: the AppUserModelID of the toasts (src/platform)
#include "crashreport.h" // a crash's signal, thread and stack on stderr (src/platform)
#include "filesync.h"    // the vault's own writes sync their data (src/platform)
#include "pdfpages.h"    // the PDF renderer's name for the event log (src/platform)
#include "platform.h"
#include "ui/devtools.h"      // design system dev tools: --gallery, --screenshot, --size … (devtools.h)
#include "ui/fallbackfonts.h" // emoji and symbol fonts where the system has none
#include "ui/gestureinsets.h" // the system's gesture zones at the window's edges (GestureInsets)
#include "ui/keyboardinsets.h" // the on-screen keyboard's height (KeyboardInsets)
#include "ui/keyboardsources.h"
#include "ui/memorykeeper.h" // freed memory goes back to the system once the app is quiet (MemoryKeeper)
#include "ui/memorypolicy.h" // what is kept for speed, and let go of while the app is away (MemoryPolicy)
#include "ui/quickmemoryhost.h" // the policy's host in the Qt Quick app: its windows and engine
#include "ui/qmlshutdown.h" // the QML gone before the engine and the application object at quit
#include "ui/smoothscroll.h" // the wheel and the scroll bars scroll like a web browser (SmoothScroll)
#include "ui/viewportobservers.h" // empty texts stop making every scroll step walk the page
#include "ui/uifonts.h" // the bundled text fonts (Inter, Literata, JetBrains Mono)
#include "ui/uiscale.h" // the interface scale ("Interface size", "Automatic" by the screen)

#include "appactivity.h"  // the app's state for the C++ without QGuiApplication (src/platform)
#include "displayratio.h" // the display's scale for the C++ without QScreen (src/platform)
#include "qtclipboard.h"  // QClipboard as the app's clipboard for the C++ without it (src/platform)
#include "qtpicturecodec.h" // QImageReader / QImageWriter as the app's picture codec for the C++ without them
#include "qturlopener.h"    // QDesktopServices as the app's URL opener for the C++ without it

#include "appcontroller.h" // the shell (src/app/shell): app state, vault, navigation
#include "appsettings.h"
#include "backdrops.h"            // a drawing's backdrop: vault paths → files (src/app/drawing)
#include "canvasimageprovider.h"  // the pictures of canvases (src/app/canvas)
#include "drawingimageprovider.h" // the previews of drawings, light or dark (src/app/drawing)
#include "localnetwork.h"         // QML loads nothing from the network (src/app/ui)
#include "logcontroller.h"        // the event log page's controller (src/app/diag)
#include "pdfpageimageprovider.h" // the thumbnails of PDF pages (src/app/drawing)
#include "pdfviewimageprovider.h" // the PDF viewer's pages (src/app/pdf)
#include "notebookdictionary.h"    // the personal dictionary: the notebook's, synced (src/app/shell)
#include "spellcheck.h"           // spell checking of the editor (src/app/editor)
#include "workspace.h"
#include "workspacesync.h"

#include "automation/uri.h"      // brulion:// addresses of a launch
#include "bridge/host.h"         // the host's clock for Rust (--now)
#include "bridge/runtime.h"      // the Rust half's start (docs/RUST.md)
#include "extensions/selftest.h" // ?selftest=extensions in the browser: hostile extensions stopped
#include "log/categories.h"
#include "log/logger.h"
#include "log/slowscope.h"
#include "notebook/share.h" // --open: files opened with Brulion

#include <QDir>
#include <QElapsedTimer>
#include <QGuiApplication>
#include <QJsonObject>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQmlFileSelector>
#include <QQuickStyle>
#include <QScopeGuard>
#include <QScreen>
#include <QStandardPaths>
#include <QTranslator>
#include <QUrl>

#include <cstdio>
#include <memory>

#ifdef BRULION_DESKTOP_INTEGRATION
// The desktop (Linux, Windows): system tray (Qt Widgets, hence QApplication) and one instance per
// session.
#include "appmessage.h"
#include "chatselftest.h"
#include "cli.h" // `brulion cli …`: the command line (src/cli)
#include "controlprotocol.h"
#include "desktop/desktoptray.h"
#include "ioselftest.h"
#include "notifyselftest.h"
#include "onboardingselftest.h"
#include "profile.h"
#include "remotecontrol.h" // --remote-control: AI agents drive the running app (brulion-cli app …)
#include "shelljourney.h"
#include "shellselftest.h"
#include "singleinstance.h"
#include "workspaceagents.h"
#include "workspacechats.h"
#include <QApplication>
#include <QJsonObject>
#include <QPointer>
#include <QThread>
#endif
#ifdef BRULION_APP_CONTROL
// AI agents drive and change the running app (the desktop's socket; in process for an agent on
// another computer, Android too).
#include "chatcontrol.h"
#include "devicepublisher.h"
#include "remotecontrol.h"
#include "workspaceagents.h"
#include "workspacechats.h"
#include <QPointer>
#endif

#ifdef Q_OS_ANDROID
#include "android/androidbridge.h"
#include "backgroundentry.h" // the background check's process (src/app/background)
#include "widgetpublisher.h"
#endif

#ifdef Q_OS_WASM
#include "wasm/wasmselftest.h"
#include "wasm/wasmshare.h"
#include "wasm/wasmshell.h"
#include "wasm/wasmstorage.h"
#include "webselftest.h"
#include <QJsonObject>
#endif

using namespace Qt::StringLiterals;
using brulion::shell::AppController;

namespace {

QString argValue(const QStringList &args, const QString &option)
{
    const qsizetype i = args.indexOf(option);
    if (i >= 0 && i + 1 < args.size())
        return args.at(i + 1);
    const QString prefix = option + u'=';
    for (const QString &arg : args) {
        if (arg.startsWith(prefix))
            return arg.mid(prefix.size());
    }
    return {};
}

} // namespace

int main(int argc, char *argv[])
{
    // A crash prints its signal, thread and stack before the process dies (Linux; crashreport.h).
    brulion::platform::installCrashReport();
    brulion::platform::installFileSync();
#ifdef BRULION_DESKTOP_INTEGRATION
    // `brulion cli …` (also `Brulion.AppImage cli …`, the AppImage's one entry point): the command
    // line for scripts and AI agents (docs/CLI.md) — before anything of the app: no window, no
    // log file, no single-instance claim, no settings.
    if (argc > 1 && qstrcmp(argv[1], "cli") == 0)
        return brulion::cli::run(argc - 1, argv + 1);
    // A browser starting the Web Clipper's host through the app's binary (an AppImage's manifest names
    // it, docs/CLIPPER.md): the command line's native messaging host, before anything of the app.
    if (brulion::cli::isNativeMessagingLaunch(argc, argv))
        return brulion::cli::run(argc, argv);
#endif
#ifdef Q_OS_ANDROID
    // The background check's own process (BackgroundCheckService.kt, docs/ANDROID.md "Checking
    // notes in the background"): no window, no QML, no settings of the app — before anything of the app.
    if (argc > 1 && qstrcmp(argv[1], brulion::background::BackgroundCheckArgument) == 0)
        return brulion::background::runBackgroundCheck(argc, argv);
    // Automation requests that write while the app is closed (AutomationService.kt, docs/ANDROID.md
    // "Automation"): a process of their own too.
    if (argc > 1 && qstrcmp(argv[1], brulion::background::AutomationArgument) == 0)
        return brulion::background::runAutomationService(argc, argv);
#endif
    brulion::ui::DevTools::applyEarlyArguments(argc, argv); // --scale (before the app exists)
#ifdef BRULION_DESKTOP_INTEGRATION
    // Wayland: the launcher's activation token, for the running Brulion a second launch hands its
    // files or its request to (read before Qt could take it for a window of this process). X11:
    // the launcher's startup notification, which such a launch ends itself (Qt's xcb plugin takes
    // the variable when the application object is made).
    const QByteArray launchToken = qgetenv("XDG_ACTIVATION_TOKEN");
    const QByteArray startupId = qgetenv("DESKTOP_STARTUP_ID");
#endif
#if defined(BRULION_DESKTOP_INTEGRATION) && defined(Q_OS_LINUX)
    // The AppImage: file pickers through xdg-desktop-portal — the desktop's own dialog on GNOME,
    // KDE, Hyprland or Sway with a portal backend (FilePicker, src/app/ui/filepicker.h). Without a
    // running portal the theme offers no dialog and FilePicker shows Qt's widget dialog. The
    // user's own QT_QPA_PLATFORMTHEME wins (scripts/appimage-build.sh drops linuxdeploy's AppRun
    // hook, which set gtk2 on GNOME and XFCE); the Nix package keeps Qt's choice (docs/NIXOS.md).
    if (qEnvironmentVariableIsSet("APPIMAGE") && !qEnvironmentVariableIsSet("QT_QPA_PLATFORMTHEME"))
        qputenv("QT_QPA_PLATFORMTHEME", "xdgdesktopportal");
#endif
    // The QML engine's garbage collector does a whole run at a time, as before Qt 6.8: Qt's
    // incremental collector (seen with 6.11.2) can free the JS wrappers and the QML properties of
    // live objects that a component creates while one of its runs is in progress — the drawing
    // toolbar's buttons then read their labels as empty and lost every change of their colour
    // ("Cannot find member data"). Read when the engine is created; the user's own value wins
    // (docs/UI.md "The QML engine's garbage collector").
    if (!qEnvironmentVariableIsSet("QV4_GC_TIMELIMIT"))
        qputenv("QV4_GC_TIMELIMIT", "0");
    // Qt Quick's texture atlas — the one texture icons and other small pictures share — is as
    // large as the window rounded up to powers of two whatever goes into it: 2048 × 1024 texels
    // (8 MB) for a 1280 × 800 window, 16 MB for a full-HD one, 2048 × 4096 (32 MB) on a phone's
    // screen. 1024 × 1024 (4 MB) holds a few hundred icons at a phone's density; a picture that
    // does not fit, or is more than half as wide or as tall as the atlas, gets a texture of its
    // own as any large one does (docs/PERFORMANCE.md "Memory: only what is in use"). Read when
    // the first window's scene graph starts; the user's own values win.
    if (!qEnvironmentVariableIsSet("QSG_ATLAS_WIDTH") && !qEnvironmentVariableIsSet("QSG_ATLAS_HEIGHT")) {
        qputenv("QSG_ATLAS_WIDTH", "1024");
        qputenv("QSG_ATLAS_HEIGHT", "1024");
    }
#ifdef BRULION_DESKTOP_INTEGRATION
    QApplication app(argc, argv);
#else
    QGuiApplication app(argc, argv);
#endif
    // The app's state for the C++ that reacts to it without QGuiApplication (platform/appactivity.h:
    // the page saved, sync and the devices woken, notifications held).
    brulion::platform::AppActivity::instance().setState(app.applicationState());
    // The system's clipboard for the C++ that copies and pastes without QClipboard
    // (platform/clipboard.h).
    brulion::platform::installQtClipboard();
    // The browser, the mail client and the file manager for the C++ that opens links and folders
    // without QDesktopServices (platform/openurl.h).
    brulion::platform::installQtUrlOpener();
    // Pictures decoded and encoded for the C++ without QImage (platform/picturecodec.h).
    brulion::platform::installQtPictureCodec();
    // The display's scale for the C++ that sizes pictures without QScreen (platform/displayratio.h),
    // read when asked: after the interface scale is applied, as the screen tells it then.
    brulion::platform::setDisplayRatioSource([] {
        const QScreen *screen = QGuiApplication::primaryScreen();
        return screen ? screen->devicePixelRatio() : 1.0;
    });
    QObject::connect(&app, &QGuiApplication::applicationStateChanged, &brulion::platform::AppActivity::instance(),
                     &brulion::platform::AppActivity::setState);
    // Last before the application object goes: QML items the engine's own destruction handed to it
    // are deleted while it still exists (ui/qmlshutdown.h; its destructor crashed deleting them).
    const auto qmlLeftovers = qScopeGuard([] { brulion::ui::deleteQmlLeftovers(); });
#ifdef BRULION_DESKTOP_INTEGRATION
    // The profile: --profile <name>, else BRULION_PROFILE, else "test" for a test run without a
    // home of its own (--selftest-*, --journey, --screenshot: never the user's own settings and
    // recent notebooks; src/ipc/profile.h).
    if (const brulion::ipc::ProfileChoice profile = brulion::ipc::applyProfile(QCoreApplication::arguments());
        !profile.error.isEmpty()) {
        std::fprintf(stderr, "brulion: %s\n", qPrintable(profile.error));
        return 2;
    } else if (profile.implied) {
        std::fprintf(stderr, "brulion: a test run without a profile of its own uses the profile \"test\" "
                             "(--profile <name> or BRULION_PROFILE choose another)\n");
    }
    // "Brulion", or a separate profile for BRULION_PROFILE (src/ipc/profile.h): the same names as
    // brulion-cli's.
    brulion::ipc::applyAppNames();
    // Windows: the toasts' name and icon, also for the portable ZIP (nothing elsewhere).
    brulion::platform::applyAppIdentity();
#else
    QGuiApplication::setApplicationName(QStringLiteral("Brulion"));
    QGuiApplication::setOrganizationName(QStringLiteral("Brulion"));
    QGuiApplication::setOrganizationDomain(QStringLiteral("januszbit.github.io"));
#endif
    QGuiApplication::setApplicationVersion(QStringLiteral(BRULION_VERSION));
#ifdef BRULION_DESKTOP_INTEGRATION
    // Wayland app id / desktop entry: io.github.januszbit.brulion.desktop (packaging/).
    QGuiApplication::setDesktopFileName(QLatin1StringView(brulion::ipc::kDesktopId));
#endif

#ifdef Q_OS_ANDROID
    // Right after the application object: the bridge picks up the notification tap that
    // cold-started the app and delivers it once the UI is connected (docs/ANDROID.md).
    auto *androidBridge = brulion::platform::AndroidBridge::instance();
#endif

    // `--open <file>…` (the desktop entry's `Exec=brulion --open %F`, Windows' "Open with"):
    // every argument after it is a file to offer in the share dialog, never an option — the
    // options are the arguments before it (notebook/share.h).
    const brulion::notebook::OpenArguments launch =
            brulion::notebook::splitOpenArguments(QCoreApplication::arguments());
    const QStringList args = launch.options;
    // brulion:// addresses (docs/UI.md "Automation"): the desktop entry's `--open %U` puts them
    // among the files, Windows' URL protocol and a launcher's `brulion <address>` among the options.
    QStringList launchUris;
    for (qsizetype i = 1; i < args.size(); ++i) {
        if (args.at(i) == u"--uri" && i + 1 < args.size())
            launchUris.append(args.at(++i));
        else if (brulion::automation::isAutomationUri(args.at(i)))
            launchUris.append(args.at(i));
    }
    QStringList launchFiles;
    QStringList fileUris; // the addresses among the files (the options' own: AppController reads them)
    for (const QString &file : launch.files) {
        if (brulion::automation::isAutomationUri(file))
            fileUris.append(file);
        else
            launchFiles.append(file); // a path or a file:// address (%U: openedFilesShare reads both)
    }
    launchUris += fileUris;
    // Dev/test options from the command line (component gallery, screenshots, forced theme
    // and language): src/app/ui/devtools.h. Without options it changes nothing.
    brulion::ui::DevTools devTools(args);
    // The real app (Main.qml), not a dev tool window (gallery, editor playground).
    const bool mainUi = devTools.rootComponent() == u"Main"_s;

#ifdef BRULION_DESKTOP_INTEGRATION
    // A second launch brings the running Brulion to the front and ends.
    std::unique_ptr<brulion::ipc::SingleInstance> singleInstance;
    QString singleInstanceProblem; // why this run has none (written to the event log below)
    if (mainUi && !devTools.screenshotMode() && !args.contains(u"--no-single-instance"_s)) {
        singleInstance = std::make_unique<brulion::ipc::SingleInstance>(brulion::ipc::SingleInstance::keyFor(
                QStandardPaths::writableLocation(QStandardPaths::AppDataLocation)));
        // --hidden (Windows' start at sign-in, the running one already there): no window. Files
        // to open go as a share, their paths made absolute here (this launch's working folder).
        const brulion::notebook::SharedContent opened =
                brulion::notebook::openedFilesShare(launchFiles, QDir::currentPath());
        const QByteArray message =
                !launchUris.isEmpty() ? brulion::ipc::uriMessage(launchUris.first(), launchToken)
                : !opened.files.isEmpty()
                        ? brulion::ipc::shareMessage(brulion::notebook::sharedContentToJson(opened), launchToken)
                        : brulion::ipc::launchMessage(args.contains(u"--capture"_s)  ? "capture"
                                                      : args.contains(u"--today"_s)  ? "today"
                                                      : args.contains(u"--hidden"_s) ? "hidden"
                                                                                     : "activate",
                                                      launchToken);
        // Windows: the running Brulion may take the foreground this launch was given.
        brulion::platform::allowForegroundActivation();
        if (singleInstance->sendToPrimary(message)) {
            // The other addresses and files of this launch follow (one message each).
            for (qsizetype i = 1; i < launchUris.size(); ++i)
                singleInstance->sendToPrimary(brulion::ipc::uriMessage(launchUris.at(i), launchToken));
            if (!launchUris.isEmpty() && !opened.files.isEmpty())
                singleInstance->sendToPrimary(
                        brulion::ipc::shareMessage(brulion::notebook::sharedContentToJson(opened), launchToken));
            // The running app keeps its own setting: a second launch cannot switch it on.
            if (args.contains(u"--remote-control"_s))
                std::fprintf(stderr, "Brulion is already running: --remote-control applies to a new run only. Turn "
                                     "remote control on in its settings (Settings → Application → For developers) or "
                                     "quit it first.\n");
            brulion::platform::endStartupNotification(startupId);
            return 0;
        }
        if (singleInstance->listen()) {
            QObject::connect(singleInstance.get(), &brulion::ipc::SingleInstance::refused, &app, [](qint64 uid) {
                qCWarning(brulion::logging::lcApp).noquote()
                        << u"Single instance: refused a connection of another user (uid %1)"_s.arg(uid);
            });
        } else if (!singleInstance->errorString().isEmpty()) {
            // Nowhere safe for it (no private runtime folder …): run without, never in the shared
            // temp folder where another user could block the start or read what is sent.
            singleInstanceProblem = singleInstance->errorString();
            singleInstance.reset();
        } else {
            // Another launch started at the same moment and is the primary: hand it the message
            // once it listens. Should it not answer, run anyway rather than not at all.
            for (int attempt = 0; attempt < 20; ++attempt) {
                QThread::msleep(100);
                if (singleInstance->sendToPrimary(message, 200)) {
                    brulion::platform::endStartupNotification(startupId);
                    return 0;
                }
            }
            singleInstanceProblem = u"another Brulion holds %1.lock but does not answer"_s.arg(singleInstance->key());
            singleInstance.reset();
        }
    }
#endif

    // The event log ("Event log", src/core/log) — after the single-instance check, so a second
    // launch never writes into the running one's log: every Qt message from here on, redacted,
    // in memory and in brulion.log (desktop: ~/.local/state/Brulion/Brulion/logs; Android: the
    // app's files dir; browser: memory only). stderr / logcat keep their output.
    using brulion::logging::Logger;
    brulion::logging::LoggerOptions logOptions;
    // The developer tools (gallery, editor playground) log to memory only.
    logOptions.directory = mainUi ? brulion::platform::logDirectory() : QString();
    // --now "2026-10-14 10:00" (reproducible screenshots): the fixed clock of DatesHelper and of
    // the event log page; the log's clock starts there too.
    const QDateTime fixedNow = QDateTime::fromString(argValue(args, u"--now"_s), u"yyyy-MM-dd HH:mm"_s);
    if (fixedNow.isValid()) {
        QElapsedTimer since;
        since.start();
        logOptions.clock = [base = fixedNow.toMSecsSinceEpoch(), since] { return base + since.elapsed(); };
    }
    // (PDF: the renderer of drawings' PDF backdrops, src/platform/pdfpages.h.)
    const QString device = brulion::platform::deviceDescription();
    const QString pdf = brulion::platform::pdfBackendName();
    logOptions.sessionInfo = u"Brulion %1 (%2, Qt %3, Rust %4, PDF: %5)"_s.arg(
            QStringLiteral(BRULION_VERSION), device, QString::fromLatin1(qVersion()), brulion::bridge::rustVersion(), pdf);
    Logger *logger = Logger::install(logOptions);
    // The Rust half (docs/RUST.md): its log records into this log, tr! through the translators
    // installed below, its clock on --now's.
    brulion::bridge::installRust();
    if (fixedNow.isValid()) {
        QElapsedTimer since;
        since.start();
        brulion::bridge::setHostClock([fixedNow, since] { return fixedNow.addMSecs(since.elapsed()); });
    }
    logger->setVerbosity(brulion::logging::Verbosity::Normal);
#ifdef BRULION_DESKTOP_INTEGRATION
    if (!singleInstanceProblem.isEmpty())
        qCWarning(brulion::logging::lcApp).noquote()
                << u"No single instance: %1. A second launch starts another Brulion, and brulion-cli app open, "
                   u"today and capture do not reach this one."_s.arg(singleInstanceProblem);
#endif
    QObject::connect(&app, &QCoreApplication::aboutToQuit, logger, &Logger::endSession);
    // Going to the background: write the log now (Android may stop the process there without
    // aboutToQuit) and note how long the app was away when it comes back.
    QObject::connect(&app, &QGuiApplication::applicationStateChanged, logger,
                     [logger, away = QElapsedTimer()](Qt::ApplicationState state) mutable {
                         const bool background = state == Qt::ApplicationSuspended || state == Qt::ApplicationHidden;
                         if (background && !away.isValid()) {
                             away.start();
                             qCInfo(brulion::logging::lcApp) << "App in the background";
                             logger->flush();
                         } else if (state == Qt::ApplicationActive && away.isValid()) {
                             qCInfo(brulion::logging::lcApp).noquote()
                                     << u"App active again after %1"_s.arg(brulion::logging::formatMs(away.elapsed()));
                             away.invalidate();
                         }
                     });
#ifdef Q_OS_WASM
    // The browser: a tab behind another is in the background too (Qt keeps it active itself).
    brulion::platform::followPageActivity();
#endif

    // English is the default UI language (Polish when --locale pl or the settings ask for it:
    // the intro's first step, Settings → General). English loads brulion_en.qm too: it holds the
    // plural forms of the English source texts.
    QTranslator translator;
    if (translator.load(QStringLiteral(":/i18n/brulion_") + devTools.language() + QStringLiteral(".qm")))
        QCoreApplication::installTranslator(&translator);
    devTools.setTranslator(&translator);

    // The bundled text fonts of the default look (ui/uifonts.h), on every platform, before any text
    // is laid out; Theme.qml takes them through DeviceInfo.
    const QStringList bundledFonts = brulion::ui::installBundledFonts();
    if (bundledFonts.size() < 3)
        qCWarning(brulion::logging::lcApp).noquote()
                << u"Bundled fonts: only %1 loaded, the system's are used instead"_s.arg(bundledFonts.join(u", "_s));

    // Emoji and symbols where the system has no font for them (ui/fallbackfonts.h), before any
    // text is laid out: Qt for WebAssembly only has DejaVu Sans and DejaVu Sans Mono (every ⏰ 🔔
    // 📅 was an empty box), some Linux systems have no emoji font, Android always has one.
#ifndef Q_OS_ANDROID
#ifdef Q_OS_WASM
    const auto fallbackPolicy = brulion::ui::FallbackFontPolicy::Always;
#else
    const auto fallbackPolicy = brulion::ui::FallbackFontPolicy::WhenMissing;
#endif
    const QList<brulion::ui::FallbackFontReport> fallbackFonts =
            brulion::ui::installFallbackFonts(fallbackPolicy, QGuiApplication::font());
    for (const brulion::ui::FallbackFontReport &font : fallbackFonts) {
        if (!font.missingAfter.isEmpty())
            qCWarning(brulion::logging::lcApp).noquote() << u"Fallback font %1 %2: %3 still drawn as boxes"_s.arg(
                    font.family, font.loaded ? u"installed"_s : u"not available"_s, font.missingAfter);
        else if (font.installed && !font.missingBefore.isEmpty())
            qCInfo(brulion::logging::lcApp).noquote()
                    << u"Fallback font %1 installed: the system fonts drew %2 as boxes"_s.arg(font.family,
                                                                                              font.missingBefore);
        else
            qCDebug(brulion::logging::lcApp).noquote() << u"Fallback font %1 %2"_s.arg(
                    font.family, font.installed ? u"installed"_s
                                 : font.loaded  ? u"available to the system's fallbacks"_s
                                                : u"not needed"_s);
    }
#endif

    QQuickStyle::setStyle(QStringLiteral("Basic"));

    // Declared before the engine: QML singletons point into them, so they must outlive the engine.
    brulion::diag::LogController logs;
    // How much of the window the on-screen keyboard covers (QML singleton KeyboardInsets), fed by
    // the platform (keyboardsources.h); --keyboard <px> simulates one.
    brulion::ui::KeyboardInsets keyboardInsets;
    if (devTools.keyboard() >= 0)
        keyboardInsets.setSimulated(devTools.keyboard());
    // The system's gesture zones at the window's edges (QML singleton GestureInsets: Android's
    // gesture navigation), fed by the platform (keyboardsources.h).
    brulion::ui::GestureInsets gestureInsets;
    // The mouse wheel moves every Flickable like a browser's smooth scrolling (smoothscroll.h).
    brulion::ui::SmoothScroll::instance();
    // An empty Text no longer makes every scroll step walk the page down to it (viewportobservers.h).
    brulion::ui::ViewportObservers::instance();
    // Memory the app frees — a page left, pictures out of reach of the view, the index built —
    // goes back to the system once it is quiet (memorykeeper.h).
    brulion::ui::MemoryKeeper *memoryKeeper = brulion::ui::MemoryKeeper::instance();
    // What the app keeps for speed — every view, popups built ahead, the spell checker's
    // dictionaries, a hidden window's graphics —: kept, unless "Save memory" is on or the system
    // says that memory is low (memorypolicy.h).
    brulion::ui::MemoryPolicy *memoryPolicy = brulion::ui::MemoryPolicy::instance();
#ifdef Q_OS_ANDROID
    // The home screen ("Save memory" on): the system counts what a background app holds against
    // it, and stops the app's timers a few seconds later (a glance at another app and back stays
    // under it).
    memoryPolicy->setHiddenMs(5000);
    QObject::connect(androidBridge, &brulion::platform::AndroidBridge::lowOnMemory, memoryPolicy,
                     &brulion::ui::MemoryPolicy::lowOnMemory);
#endif
    // Qt Quick opens file: URLs itself: a URL property naming a file of another machine (on Windows
    // a connection to it) is emptied, unless it is the open notebook's (localnetwork.h). Installed
    // in the app's one QML engine (every window and self-test lives in it); before the controller,
    // whose workspace updates it until the end.
    brulion::ui::RemoteFileUrlGuard fileUrlGuard;
    std::unique_ptr<AppController> controller;
#ifdef BRULION_DESKTOP_INTEGRATION
    std::unique_ptr<brulion::shell::DesktopTray> tray;
#endif
#if QT_CONFIG(qml_network)
    // Pictures come from the vault and icons from the resources: the engine refuses remote URLs,
    // so no rich text (a note's rendered Markdown) can make it fetch one (localnetwork.h).
    brulion::ui::LocalOnlyNetworkFactory networkFactory;
#endif
    QQmlApplicationEngine engine;
#if QT_CONFIG(qml_network)
    engine.setNetworkAccessManagerFactory(&networkFactory);
#endif
    engine.addUrlInterceptor(&fileUrlGuard);
    // The policy's host: the application's state, its windows, the engine's garbage (memoryhost.h).
    auto memoryHost = std::make_unique<brulion::ui::QuickMemoryHost>(&engine);
#if defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
    // A hidden window (the tray, minimised) gives up its scene graph and its graphics context too:
    // tried on X11 and Wayland with Mesa (docs/PERFORMANCE.md "Memory: only what is in use");
    // elsewhere only with BRULION_RELEASE_GRAPHICS=1 until it was tried there.
    memoryHost->setReleasesGraphics(true);
#endif
    memoryPolicy->setHost(std::move(memoryHost));
    QObject::connect(&engine, &QQmlApplicationEngine::objectCreationFailed, &app,
                     [] { QCoreApplication::exit(1); }, Qt::QueuedConnection);
    // image://drawing/…: the previews of drawings in the light or the dark theme (Workspace::drawingUrl).
    engine.addImageProvider(u"drawing"_s, new brulion::drawingview::DrawingImageProvider);
    // image://canvas/…: the pictures of canvases (CanvasCards::canvasUrl, the sync center's tiles).
    engine.addImageProvider(u"canvas"_s, new brulion::canvasview::CanvasImageProvider);
    // image://pdfpage/…: the thumbnails of a PDF's pages in the backdrop's page picker.
    engine.addImageProvider(u"pdfpage"_s, new brulion::drawingview::PdfPageImageProvider);
    // image://pdfview/…: the PDF viewer's pages and detail pictures (docs/UI.md "PDF viewer"), drawn
    // asynchronously on its own threads; only where a renderer is built in (the browser has none).
    if (brulion::platform::pdfAvailable())
        engine.addImageProvider(u"pdfview"_s, new brulion::pdfview::PdfViewImageProvider);
    // A drawing's backdrop (DrawingBackdrops): vault paths are files of the open notebook.
    brulion::drawingview::DrawingBackdrops::setPathResolver([&controller](const QString &path) {
        return controller && controller->workspace() ? controller->workspace()->absoluteFilePath(path) : QString();
    });
    brulion::drawingview::DrawingBackdrops::setImporter([&controller](const QString &name, const QByteArray &data) {
        return controller && controller->workspace() ? controller->workspace()->importAttachment(name, data)
                                                     : QString();
    });
    devTools.attach(&engine); // --size, --screenshot
    brulion::ui::connectKeyboardSources(&keyboardInsets, &engine);
    brulion::ui::connectGestureSources(&gestureInsets, &engine);
#ifdef BRULION_APP_CONTROL
    // After the engine: it drives the engine's window and goes before it.
    std::unique_ptr<brulion::shell::RemoteControl> remoteControl;
#endif

    // The shell's controller: settings, the vault, navigation (src/app/shell/appcontroller.h).
    const auto createController = [&](const QString &settingsFile) {
        AppController::Options options;
        options.settingsFile = settingsFile;
        options.arguments = args;
        options.openFiles = launchFiles + fileUris;
        options.workingDirectory = QDir::currentPath();
        options.checkForUpdates = !args.contains(u"--selftest-shell"_s);
        controller = std::make_unique<AppController>(options);
        // The open notebook's pictures pass the URL guard also from \\server\share.
        brulion::shell::Workspace *workspace = controller->workspace();
        const auto guardNotebook = [&fileUrlGuard, workspace] { fileUrlGuard.setNotebooks({workspace->rootPath()}); };
        QObject::connect(workspace, &brulion::shell::Workspace::openChanged, workspace, guardNotebook);
        guardNotebook();
        // What a route or a notebook left behind, and what the index's worker threads freed.
        QObject::connect(controller.get(), &AppController::currentRouteChanged, memoryKeeper,
                         &brulion::ui::MemoryKeeper::released);
        QObject::connect(workspace, &brulion::shell::Workspace::readyChanged, memoryKeeper,
                         &brulion::ui::MemoryKeeper::released);
        QObject::connect(workspace, &brulion::shell::Workspace::openChanged, memoryKeeper,
                         &brulion::ui::MemoryKeeper::released);
        QObject::connect(workspace, &brulion::shell::Workspace::memoryFreed, memoryKeeper,
                         &brulion::ui::MemoryKeeper::released);
        if (fixedNow.isValid()) {
            controller->setClock([fixedNow] { return fixedNow; });
            logs.setClock([fixedNow] { return fixedNow; });
        }
        // The saved UI language, unless --locale overrides it for this run.
        if (argValue(args, u"--locale"_s).isEmpty())
            devTools.setLanguage(controller->settings()->language());
        QObject::connect(controller.get(), &AppController::languageChanged, &devTools,
                         &brulion::ui::DevTools::setLanguage);
#ifdef Q_OS_WASM
        // The loading screen of the next start speaks the chosen language (wasm/index.html).
        brulion::platform::rememberShellLanguage(controller->settings()->language());
        QObject::connect(controller->settings(), &brulion::shell::AppSettings::languageChanged, controller.get(),
                         [settings = controller->settings()] {
                             brulion::platform::rememberShellLanguage(settings->language());
                         });
#endif
        // The detailed event log (Settings → Application, the event log page) is a device setting.
        brulion::shell::AppSettings *settings = controller->settings();
        logs.setDetailed(settings->value(u"diagnostics/logVerbosity"_s).toString() == u"detailed");
        logs.setPersistVerbosity(
                [settings](const QString &verbosity) { settings->setValue(u"diagnostics/logVerbosity"_s, verbosity); });
        logs.setRecentSyncs([ctl = controller.get()] { return ctl->workspace()->sync()->historyLines(5); });
        // Spell checking of the editor (docs/UI.md "Spell checking") follows the device's settings
        // and the UI language; words added in the editor's menu go to the open notebook's dictionary.
        brulion::editor::SpellCheck *spell = brulion::editor::SpellCheck::instance();
        spell->setUiLanguage(devTools.language());
        spell->setLanguageSetting(settings->spellLanguages());
        // The open notebook's dictionary (synced), the device's list without one.
        auto *dictionary = new brulion::shell::NotebookDictionary(workspace, settings, spell);
        spell->setPersonalWords(dictionary->words());
        spell->setEnabled(settings->spellCheck());
        spell->setWholePage(settings->spellWholePage());
        // Ready at once by default (memorypolicy.h): the dictionaries stay loaded unless "Save
        // memory" is on.
        memoryPolicy->setSavesMemory(settings->saveMemory());
        const auto spellIdle = [spell, memoryPolicy] {
            spell->setIdleMs(memoryPolicy->keepsEverything() ? 0 : brulion::editor::SpellCheck::DefaultIdleMs);
        };
        spellIdle();
        QObject::connect(settings, &brulion::shell::AppSettings::saveMemoryChanged, memoryPolicy,
                         [memoryPolicy, settings] { memoryPolicy->setSavesMemory(settings->saveMemory()); });
        QObject::connect(memoryPolicy, &brulion::ui::MemoryPolicy::limitsChanged, spell, spellIdle);
        QObject::connect(&devTools, &brulion::ui::DevTools::languageChanged, settings,
                         [spell, &devTools] { spell->setUiLanguage(devTools.language()); });
        // OCR's "auto" languages too (docs/UI.md "Searching attachments").
        workspace->attachments()->setUiLanguage(devTools.language());
        QObject::connect(&devTools, &brulion::ui::DevTools::languageChanged, workspace,
                         [workspace, &devTools] { workspace->attachments()->setUiLanguage(devTools.language()); });
        QObject::connect(settings, &brulion::shell::AppSettings::spellCheckChanged, spell,
                         [spell, settings] { spell->setEnabled(settings->spellCheck()); });
        QObject::connect(settings, &brulion::shell::AppSettings::spellWholePageChanged, spell,
                         [spell, settings] { spell->setWholePage(settings->spellWholePage()); });
        QObject::connect(settings, &brulion::shell::AppSettings::spellLanguagesChanged, spell,
                         [spell, settings] { spell->setLanguageSetting(settings->spellLanguages()); });
        QObject::connect(dictionary, &brulion::shell::NotebookDictionary::wordsChanged, spell,
                         [spell, dictionary] { spell->setPersonalWords(dictionary->words()); });
        QObject::connect(spell, &brulion::editor::SpellCheck::personalWordsEdited, dictionary,
                         [spell, dictionary] { dictionary->setWords(spell->personalWords()); });
        // Its dictionaries go while the app is away (and by themselves when nothing was checked
        // for a while); what they held goes back to the system.
        QObject::connect(memoryPolicy, &brulion::ui::MemoryPolicy::letGo, spell, [spell] { spell->unload(); });
        QObject::connect(spell, &brulion::editor::SpellCheck::unloaded, memoryKeeper,
                         &brulion::ui::MemoryKeeper::released);
        QObject::connect(controller.get(), &AppController::quitRequested, &app, &QCoreApplication::quit,
                         Qt::QueuedConnection);
#ifdef BRULION_DESKTOP_INTEGRATION
        if (mainUi && !devTools.screenshotMode()) {
            tray = std::make_unique<brulion::shell::DesktopTray>(controller.get());
            controller->setTrayAvailable(tray->isAvailable());
            QObject::connect(tray.get(), &brulion::shell::DesktopTray::availableChanged, controller.get(),
                             &AppController::setTrayAvailable);
        }
        if (singleInstance) {
            // A second launch or brulion-cli (`app open …`): src/ipc/appmessage.h.
            QObject::connect(singleInstance.get(), &brulion::ipc::SingleInstance::messageReceived, controller.get(),
                             [ctl = controller.get()](const QByteArray &line) {
                                 const auto message = brulion::ipc::parseMessage(line);
                                 if (!message) {
                                     qCWarning(brulion::logging::lcApp) << "Ignoring a malformed instance message";
                                     return;
                                 }
                                 ctl->handleInstanceMessage(message->verb, message->payload);
                             });
        }
#endif
#ifdef Q_OS_WASM
        // The share target launched in another tab while Brulion runs here (wasm/index.html hands
        // the share over): the share dialog, as for a share that started this tab (--share-query).
        auto *shares = new brulion::platform::WasmShare(controller.get());
        // A web+brulion: address another tab was opened with comes the same way
        // ("brulion-uri=<address>", wasm/index.html): checked as any link's.
        QObject::connect(shares, &brulion::platform::WasmShare::received, controller.get(),
                         [ctl = controller.get()](const QString &query) {
                             if (query.startsWith(u"brulion-uri="_s))
                                 ctl->receiveUri(QUrl::fromPercentEncoding(query.mid(12).toUtf8()), u"web"_s);
                             else
                                 ctl->receiveShareQuery(query);
                         });
        // ?selftest=share (scripts/wasm-smoke.mjs --share): what the share dialog shows, and
        // whether it was asked to open.
        if (args.contains(u"--selftest-share"_s)) {
            auto dialogShown = std::make_shared<bool>(false);
            const auto publish = [ctl = controller.get(), dialogShown] {
                QJsonObject result = QJsonObject::fromVariantMap(ctl->pendingShare());
                result.insert(u"dialog"_s, *dialogShown);
                brulion::platform::publishSelfTestResult("brulionShareSelfTest", result);
            };
            QObject::connect(controller.get(), &AppController::pendingShareChanged, controller.get(),
                             [publish, dialogShown] {
                                 *dialogShown = false; // a new share: its own dialog follows
                                 publish();
                             });
            QObject::connect(controller.get(), &AppController::uiActionRequested, controller.get(),
                             [publish, dialogShown](const QString &action) {
                                 if (action != u"share")
                                     return;
                                 *dialogShown = true;
                                 publish();
                             });
        }
#endif
#ifdef Q_OS_ANDROID
        QObject::connect(androidBridge, &brulion::platform::AndroidBridge::activated, controller.get(),
                         &AppController::openNotification);
        // "Share → Brulion" (ShareActivity.kt): the share dialog once a notebook is ready.
        QObject::connect(androidBridge, &brulion::platform::AndroidBridge::shared, controller.get(),
                         [ctl = controller.get()](const QByteArray &json) { ctl->receiveShareJson(json); });
        // brulion:// links and automation intents that need the window (AutomationActivity.kt).
        QObject::connect(androidBridge, &brulion::platform::AndroidBridge::uriReceived, controller.get(),
                         [ctl = controller.get()](const QString &uri) { ctl->receiveUri(uri, u"android"_s); });
        // The home-screen widgets' snapshot and the entries their quick add queued (docs/ANDROID.md).
        if (mainUi)
            new brulion::widgets::WidgetPublisher(controller.get());
#endif
    };
    const auto startUi = [&] {
        // QQmlApplicationEngine resolves every URL (QML types, images, icons) through a
        // QQmlFileSelector, which looks up +<selector>/ variants in the resources: about a third
        // of the QML type loading before the first window on a phone-class CPU. Brulion has no
        // file selector directories (src/app/CMakeLists.txt checks): remove it. get() initialises
        // the engine as its first load would, at the same moment (locale, Qt translations); it is
        // deprecated, but the only way to the selector the engine creates in its first load.
        QT_WARNING_PUSH
        QT_WARNING_DISABLE_DEPRECATED
        delete QQmlFileSelector::get(&engine);
        QT_WARNING_POP
#ifdef BRULION_DESKTOP_INTEGRATION
        // The interface scale (Settings → Appearance → "Interface size", ui/uiscale.h): set before
        // the first window, "Automatic" by the screen Brulion starts on. Not where the size is
        // given already (QT_SCALE_FACTOR, --scale), nor for reproducible runs (--size, screenshots,
        // a headless platform).
        if (mainUi && !qEnvironmentVariableIsSet("QT_SCALE_FACTOR") && argValue(args, u"--size"_s).isEmpty()
            && !devTools.screenshotMode() && QGuiApplication::platformName() != u"offscreen"
            && QGuiApplication::platformName() != u"minimal") {
            const QScreen *screen = QGuiApplication::primaryScreen();
            controller->enableInterfaceScale(
                    brulion::ui::autoInterfaceScale(screen ? screen->availableGeometry().size() : QSize()));
        }
#endif
        engine.loadFromModule("Brulion", devTools.rootComponent()); // "Main", "Gallery", …
        if (mainUi)
            controller->start(); // open the last vault or show onboarding
#ifdef BRULION_DESKTOP_INTEGRATION
        // Key routing and focus of the real shell, headless (tests/app/shell: tst_shell_qml).
        if (mainUi && args.contains(u"--selftest-shell"_s))
            brulion::shell::startShellSelfTest(&engine, controller.get());
        // The start screen: recent notebooks (missing, removed), layout, the primary action
        // (tests/app/shell: tst_shell_onboarding_qml).
        if (mainUi && args.contains(u"--selftest-onboarding"_s))
            brulion::shell::startOnboardingSelfTest(&engine, controller.get());
        // The AI chat: an answer's boxes, an agent's menus, Code mode on a phone, selecting an
        // answer's text (tests/app/shell: tst_shell_chat_qml).
        if (mainUi && args.contains(u"--selftest-chat"_s))
            brulion::shell::startChatSelfTest(&engine, controller.get());
        // The ways to the import screen and an import (tests/app/io: tst_appio_import_qml).
        if (mainUi && args.contains(u"--selftest-import"_s))
            brulion::ioviews::startImportSelfTest(&engine, controller.get());
        // Settings → Reminders: the sounds of reminders and alarms (tests/app/notify).
        if (mainUi && args.contains(u"--selftest-sounds"_s))
            brulion::notify::startSoundsSelfTest(&engine, controller.get());
        // A first-time user's walk through the app with a screenshot per step (shelljourney.h).
        if (const QString journey = argValue(args, u"--journey"_s); mainUi && !journey.isEmpty())
            brulion::shell::startShellJourney(&engine, controller.get(), journey);
#endif
#ifdef BRULION_APP_CONTROL
        // AI agents and scripts drive the running app (remotecontrol.h): over a socket of its own on
        // the desktop — with --remote-control, or while the device setting is on (Settings →
        // Application); it listens only then — and in process for an AI agent on another computer
        // whose tools there reach this app through that computer (acp serve's tunnel; Android, which
        // has no socket, so only). It exists for the settings page also in --screenshot runs.
        if (mainUi) {
            brulion::shell::RemoteControl::Options remote;
#ifdef BRULION_DESKTOP_INTEGRATION
            const QString instanceKey = brulion::ipc::SingleInstance::keyFor(
                    QStandardPaths::writableLocation(QStandardPaths::AppDataLocation));
            remote.key = brulion::ipc::controlKeyFor(instanceKey);
            remote.forced = args.contains(u"--remote-control"_s);
#endif
            remote.language = [&devTools] { return devTools.language(); };
            remoteControl = std::make_unique<brulion::shell::RemoteControl>(&engine, controller.get(), remote);
            const QPointer<brulion::shell::RemoteControl> control(remoteControl.get());
            brulion::shell::WorkspaceAgents *agents = controller->workspace()->chats()->agents();
#ifdef BRULION_DESKTOP_INTEGRATION
            // An AI agent the user let change the app (its "Let it change the app while it runs")
            // reaches this socket with a grant of its own while it runs (docs/CLI.md "Live changes").
            agents->setAppGrants(
                    [control](const QString &client) { return control ? control->grant(client) : QString(); },
                    [control](const QString &token) {
                        if (control)
                            control->revokeGrant(token);
                    });
            // Their tools are told which app this is (an agent may not pass on the environment its
            // socket is found from: Codex gives its MCP servers HOME, PATH … only).
            agents->setAppInstance(instanceKey);
            // Every agent with Brulion's tools may hand other partners of the chat a task (a
            // sub-conversation): a grant of the chat alone for each of its conversations.
            agents->setChatGrants(
                    [control](const QString &client) { return control ? control->chatGrant(client) : QString(); },
                    [control](const QString &token) {
                        if (control)
                            control->revokeGrant(token);
                    });
            // The webhooks of scheduled conversations (hookserver.h): their server passes each one
            // on with a grant of its own (chatHook alone).
            controller->workspace()->chats()->hooks()->setGrants(
                    [control] { return control ? control->hookGrant() : QString(); },
                    [control](const QString &token) {
                        if (control)
                            control->revokeGrant(token);
                    });
            // "Share agents with the phone" (agentshare.h): its `acp serve` follows and steers the
            // app's own conversations for the phone with a grant of its own (each process its own).
            controller->workspace()->chats()->share()->setAppGrants(
                    [control]() -> brulion::shell::AgentShare::AppGrant {
                        if (!control)
                            return {};
                        const QString token = control->shareGrant();
                        return {control->socketPath(), token};
                    },
                    [control](const QString &token) {
                        if (control)
                            control->revokeGrant(token);
                    });
#endif
            // An agent on another computer: its grants answered here, in process (core acp/apptunnel.h).
            brulion::shell::WorkspaceAgents::AppControl inProcess;
            inProcess.grant = [control](const QString &client, bool chatOnly) {
                return control ? control->localGrant(client, chatOnly) : QString();
            };
            inProcess.revoke = [control](const QString &token) {
                if (control)
                    control->revokeGrant(token);
            };
            inProcess.call = [control](const QString &token, const QString &method, const QJsonObject &params,
                                       std::function<void(const brulion::acp::AppAnswer &)> done,
                                       std::function<bool()> waiting) {
                if (!control) {
                    done(brulion::acp::AppAnswer::failure(u"not_ready"_s, u"The app is closing"_s));
                    return;
                }
                const brulion::ipc::ControlReply reply(
                        QJsonValue(),
                        [done](const brulion::ipc::ControlReply::Answer &a) {
                            done(a.ok ? brulion::acp::AppAnswer::success(a.result)
                                      : brulion::acp::AppAnswer::failure(a.code, a.message, a.details));
                        },
                        std::move(waiting));
                control->dispatch(token, method, params, reply);
            };
            agents->setAppControl(inProcess);
            // A phone or the browser (it cannot serve): its own conversations shared with the user's
            // other devices through its hosts, what they ask of it done by the chat control as the
            // user (devicepublisher.h; docs/CODE.md "The user's devices and their threads").
            if (brulion::shell::WorkspaceAgents::publishes()) {
                brulion::shell::DevicePublisher *publisher = agents->publisher();
                const QString shareToken = control->localShareGrant(u"Brulion on your other devices"_s);
                publisher->setLive([control](const QString &path) {
                    return control ? control->chatControl()->liveNow(path) : QJsonObject();
                });
                publisher->setDispatch(
                        [control,
                         shareToken](const QString &method, const QJsonObject &params,
                                     std::function<void(const brulion::shell::DevicePublisher::Answer &)> done) {
                            if (!control) {
                                done({false, {}, u"not_ready"_s, u"The app is closing"_s});
                                return;
                            }
                            const brulion::ipc::ControlReply reply(
                                    QJsonValue(), [done](const brulion::ipc::ControlReply::Answer &a) {
                                        done({a.ok, a.result.toObject(), a.code, a.message});
                                    });
                            control->dispatch(shareToken, method, params, reply);
                        });
                QObject::connect(control->chatControl(), &brulion::shell::ChatControl::revisionChanged, publisher,
                                 &brulion::shell::DevicePublisher::changed);
                publisher->changed();
            }
        }
#endif
#ifdef Q_OS_WASM
        // ?selftest=webpictures,pen (tests/web): pictures from the internet and the pen, in the
        // real UI, once the notebook is open (src/app/diag/webselftest.h).
        brulion::diag::startBrowserSelfTests(&engine, controller.get(), args,
                                             [](const char *name, const QJsonObject &result) {
                                                 brulion::platform::publishSelfTestResult(name, result);
                                             });
#endif
    };

#ifdef Q_OS_WASM
    // Browser: the file system lives in memory. Load the vault and app data from IndexedDB
    // first; changes are written back automatically (docs/WEB.md). Settings live in the app
    // data folder there (QSettings' browser backend is asynchronous).
    namespace wasm = brulion::platform;
    wasm::WasmStorage storage;
    QObject::connect(&storage, &wasm::WasmStorage::error, &app, [&controller](const QString &message) {
        if (controller)
            controller->toast(QCoreApplication::translate("main", "Saving to the browser's storage failed: %1").arg(message),
                              u"error"_s);
    });
    // The index cache did not fit (its own mount: notes, History and settings were saved): its
    // files are gone, and the open notebook writes no new one. No toast — nothing is lost.
    QObject::connect(&storage, &wasm::WasmStorage::cacheNotSaved, &app,
                     [&controller](const QString &, const QString &message) {
                         if (controller && controller->workspace())
                             controller->workspace()->stopIndexCache(message);
                     });
    // The backups' own mount: a copy the quota cannot take goes again (the older ones stay), and
    // pruning waits until IndexedDB has the new one. Mount errors never touch notes or History.
    QObject::connect(&storage, &wasm::WasmStorage::backupsNotSaved, &app, [&controller](const QString &message) {
        if (controller && controller->workspace())
            controller->workspace()->backups()->storageRefused(message);
    });
    QObject::connect(&storage, &wasm::WasmStorage::flushed, &app, [&controller, &storage](bool ok) {
        // (A mount that could not be loaded is skipped by the write-back: its success says nothing.)
        if (ok && storage.backupsLoadError().isEmpty() && !storage.hasPendingChanges() && controller
            && controller->workspace())
            controller->workspace()->backups()->storageFlushed();
    });
    QObject::connect(
        &storage, &wasm::WasmStorage::ready, &engine,
        [&storage, &controller, &createController, &startUi] {
            const QStringList args = QCoreApplication::arguments();
            if (args.contains(QStringLiteral("--selftest-storage")))
                wasm::runStorageSelfTest(&storage);
            if (args.contains(QStringLiteral("--selftest-notify")))
                wasm::runNotifierSelfTest();
            wasm::setShellStage(wasm::ShellStage::StartingUi);
            createController(QStandardPaths::writableLocation(QStandardPaths::AppDataLocation)
                             + u"/settings.ini"_s);
            controller->workspace()->backups()->setDeferUntilStored(storage.isBackedByIndexedDb());
            // Reported before the controller existed.
            if (!storage.backupsLoadError().isEmpty())
                controller->workspace()->backups()->setStorageUnavailable(storage.backupsLoadError());
            startUi();
            wasm::hideShellLoadingScreen();
            // Private mode or blocked site data: nothing reaches IndexedDB. Say so before the
            // user writes anything — the notes would be gone with the tab.
            if (!storage.isBackedByIndexedDb())
                controller->toast(QCoreApplication::translate(
                                      "main", "This browser does not let Brulion store data, so notes last only until "
                                              "this tab is closed. Allow site data (or leave private mode), or export "
                                              "your notes before closing."),
                                  u"error"_s);
        },
        Qt::SingleShotConnection);
    // ?selftest=glyphs (scripts/wasm-smoke.mjs --glyphs): did the fallback fonts load and draw
    // Brulion's emoji and symbols?
    if (args.contains(u"--selftest-glyphs"_s))
        wasm::publishSelfTestResult("brulionGlyphSelfTest", brulion::ui::fallbackFontsJson(fallbackFonts));
    // ?selftest=extensions (scripts/wasm-smoke.mjs --extensions): hostile extensions stopped by the
    // engine's limits in the browser too — no threads, JavaScript's clock (extensions/selftest.h).
    if (args.contains(u"--selftest-extensions"_s))
        wasm::publishSelfTestResult("brulionExtensionsSelfTest",
                                    QJsonObject::fromVariantMap(brulion::extensions::hostileSelfTest()));
    // ?selftest=pickfiles,savefile in a test tab (scripts/wasm-smoke.mjs --pick-files): the
    // browser's file picker and download at the next clicks.
    if (args.contains(u"--selftest-pickfiles"_s) || args.contains(u"--selftest-savefile"_s))
        wasm::runFilePickerSelfTest(args.contains(u"--selftest-pickfiles"_s), args.contains(u"--selftest-savefile"_s));
    // Before the storage asks for its lock: whenever this tab holds it, a share another tab hands
    // over is answered (wasm/index.html waits for that answer).
    wasm::WasmShare::listen();
    wasm::setShellStage(wasm::ShellStage::LoadingNotes);
    storage.start();
#else
    createController(QString());
    startUi();
#endif
    const int code = QGuiApplication::exec();
    // The windows go first, while the engine, the controller and the application object still exist,
    // and with them what their views hand to the application object as the app quits
    // (ui/qmlshutdown.h: a crash at quit otherwise).
    brulion::ui::releaseQmlWindows(&engine);
    brulion::drawingview::DrawingBackdrops::setPathResolver({});
    brulion::drawingview::DrawingBackdrops::setImporter({});
    if (controller)
        controller->settings()->sync();
    return code;
}
