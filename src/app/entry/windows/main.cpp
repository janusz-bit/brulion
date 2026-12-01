// brulion-atrament — Brulion on Windows without Qt Quick (docs/ATRAMENT.md "The app's entry", M4):
// Atrament's own Win32 platform, Qt's loop for the app's QtCore C++ — on Windows that loop
// (QEventDispatcherWin32) gets and dispatches the thread's messages, the Atrament windows' too, and
// the platform runs its tasks and timers under any loop (win32platform.h) — the entry's root in the
// window, UI Automation for screen readers.
//
//   brulion-atrament --vault <notebook folder> [--profile <name>]
//
// The fonts: the folder in BRULION_ATRAMENT_FONTS, else <prefix>/share/brulion/fonts beside an
// installed program (BRULION_INSTALL_ATRAMENT_ENTRY: <prefix>/bin/brulion-atrament.exe), else the
// source tree's assets/fonts. The command line, the folders and the fonts' search are the Linux
// entry's (linux/linuxstart.h: nothing in it is Linux's).
#include "appentry.h"
#include "linuxstart.h"
#include "profile.h"
#include "ui/atrament.h"
#include "win32/win32accessibility.h"
#include "win32/win32platform.h"

#include <QCoreApplication>
#include <QLocale>
#include <QMetaObject>
#include <QTranslator>

#include <cstdio>
#include <memory>

// (After Qt's headers: windows.h's macros stay out of them.)
#include <windows.h>

using namespace brulion;
namespace at = brulion::atrament;

namespace {

// Ctrl+C, Ctrl+Break and the console closed end the loop as closing the window does: the
// notebook's writes finish and the app quits cleanly. (Windows calls it on a thread of its own.)
BOOL WINAPI quitOnConsoleEvent(DWORD event)
{
    if (event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT && event != CTRL_CLOSE_EVENT)
        return FALSE;
    if (QCoreApplication *app = QCoreApplication::instance())
        QMetaObject::invokeMethod(app, &QCoreApplication::quit, Qt::QueuedConnection);
    return TRUE;
}

} // namespace

int main(int argc, char **argv)
{
    const std::shared_ptr<at::win32::Win32Platform> platform = at::win32::Win32Platform::create();
    if (!platform) {
        std::fprintf(stderr, "brulion-atrament: no window class (no desktop)\n");
        return 2;
    }
    // The last window closed ends Qt's loop (WM_QUIT), as the platform's own loop would end.
    platform->quitWhenAllClosed();
    QCoreApplication qapp(argc, argv);
    SetConsoleCtrlHandler(quitOnConsoleEvent, TRUE);
    // The profile (--profile, BRULION_PROFILE) and the app's names: the same as the Qt app's.
    if (const ipc::ProfileChoice profile = ipc::applyProfile(QCoreApplication::arguments()); !profile.error.isEmpty()) {
        std::fprintf(stderr, "brulion-atrament: %s\n", qPrintable(profile.error));
        return 2;
    }
    ipc::applyAppNames();
    // The app's words in the system's language (its translation, as the Qt app's: ":/i18n/").
    QTranslator translator;
    if (translator.load(QLocale::system(), QStringLiteral("brulion"), QStringLiteral("_"), QStringLiteral(":/i18n")))
        QCoreApplication::installTranslator(&translator);

    app::LinuxStart start = app::linuxStart(QCoreApplication::arguments(),
                                            app::fontsFolder(qEnvironmentVariable("BRULION_ATRAMENT_FONTS"),
                                                             QCoreApplication::applicationDirPath(),
                                                             QStringLiteral(BRULION_ATRAMENT_FONTS)));
    if (!start.error.isEmpty()) {
        std::fprintf(stderr, "brulion-atrament: %s\n", qPrintable(start.error));
        return 2;
    }
    app::AppEntry entry = app::makeApp(platform, std::move(start.start));
    if (!entry.error.empty()) {
        std::fprintf(stderr, "brulion-atrament: %s\n", entry.error.c_str());
        return 1;
    }
    const std::unique_ptr<at::PlatformWindow> host = platform->openWindow({u"Brulion", {1100, 800}, ipc::kDesktopId});
    const app::OpenedApp opened = app::openApp(entry, *host);
    at::win32::exposeToUiAutomation(*host, *opened.window);
    const int code = QCoreApplication::exec();
    SetConsoleCtrlHandler(quitOnConsoleEvent, FALSE);
    entry = {}; // (the app and its views before the window: they draw into it)
    return code;
}
