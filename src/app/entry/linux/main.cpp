// brulion-atrament — Brulion on Linux without Qt Quick (docs/ATRAMENT.md "The app's entry", M4's
// gate): Atrament's own Wayland platform (X11 without a compositor), Qt's loop run as its rounds
// (qtloop/qtdispatcher.h over freedesktop/qtloophost.h) for the app's QtCore C++, the entry's root in the window.
//
//   brulion-atrament --vault <notebook folder> [--profile <name>]
//
// The fonts: the folder in BRULION_ATRAMENT_FONTS, else <prefix>/share/brulion/fonts beside an
// installed program (BRULION_INSTALL_ATRAMENT_ENTRY), else the source tree's assets/fonts.
#include "appentry.h"
#include "freedesktop/qtloophost.h"
#include "linuxstart.h"
#include "profile.h"
#include "qtloop/qtdispatcher.h"
#include "ui/atrament.h"
#if defined(BRULION_ENTRY_WAYLAND)
#include "wayland/waylandplatform.h"
#endif
#if defined(BRULION_ENTRY_X11)
#include "x11/x11platform.h"
#endif

#include <QCoreApplication>
#include <QLocale>
#include <QTranslator>

#include <csignal>
#include <cstdio>

#include <sys/signalfd.h>
#include <unistd.h>

using namespace brulion;
namespace at = brulion::atrament;
using namespace Qt::StringLiterals;

namespace {

std::shared_ptr<at::freedesktop::LoopPlatform> connectPlatform()
{
#if defined(BRULION_ENTRY_WAYLAND)
    if (auto wayland = at::wayland::WaylandPlatform::connect())
        return wayland;
#endif
#if defined(BRULION_ENTRY_X11)
    if (auto x11 = at::x11::X11Platform::connect())
        return x11;
#endif
    return nullptr;
}

// SIGTERM and SIGINT (a session's end, Ctrl+C) end the loop as closing the window does: the notebook's
// writes finish and the app quits cleanly. Blocked for every thread (the workers start after this),
// read from a signalfd the platform's loop watches.
int quitOnSignals(at::freedesktop::EventLoop &loop)
{
    sigset_t signals;
    sigemptyset(&signals);
    sigaddset(&signals, SIGTERM);
    sigaddset(&signals, SIGINT);
    pthread_sigmask(SIG_BLOCK, &signals, nullptr);
    const int fd = signalfd(-1, &signals, SFD_CLOEXEC | SFD_NONBLOCK);
    loop.watch(fd, [fd] {
        signalfd_siginfo info;
        while (read(fd, &info, sizeof info) == sizeof info) { }
        QCoreApplication::quit();
    });
    return fd;
}

} // namespace

int main(int argc, char **argv)
{
    const std::shared_ptr<at::freedesktop::LoopPlatform> platform = connectPlatform();
    if (!platform) {
        std::fprintf(stderr, "brulion-atrament: no Wayland compositor (WAYLAND_DISPLAY) nor X server (DISPLAY)\n");
        return 2;
    }
    // Qt's loop is the platform's: its rounds, until every window is closed (or the display is lost).
    const at::freedesktop::LoopPlatform::Driver driver = platform->driver();
    at::freedesktop::QtLoopHost loop(
            driver.loop,
            [driver](std::chrono::milliseconds wait) {
                const bool ok = driver.round(wait);
                if (driver.allClosed())
                    QCoreApplication::quit();
                return ok;
            },
            [] { QCoreApplication::exit(1); });
    QCoreApplication::setEventDispatcher(new at::qtloop::QtDispatcher(loop));
    QCoreApplication qapp(argc, argv); // (after the loop: its end takes the dispatcher)
    const int signals = quitOnSignals(driver.loop);
    // The profile (--profile, BRULION_PROFILE) and the app's names: the same as the Qt app's.
    if (const ipc::ProfileChoice profile = ipc::applyProfile(QCoreApplication::arguments()); !profile.error.isEmpty()) {
        std::fprintf(stderr, "brulion-atrament: %s\n", qPrintable(profile.error));
        return 2;
    }
    ipc::applyAppNames();
    // The app's words in the system's language (its translation, as the Qt app's: ":/i18n/").
    QTranslator translator;
    if (translator.load(QLocale::system(), u"brulion"_s, u"_"_s, u":/i18n"_s))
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
    platform->exposeAccessibility(*host, *opened.window, "brulion");
    const int code = QCoreApplication::exec();
    entry = {}; // (the app and its views before the window: they draw into it)
    driver.loop.unwatch(signals);
    close(signals);
    return code;
}
