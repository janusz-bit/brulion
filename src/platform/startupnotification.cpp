// endStartupNotification (platform.h): the one function of the platform's basics that needs a window
// (QWindow, QGuiApplication), apart from platform.cpp so that what links only the basics — the app's
// entry without Qt Quick, through copySensitiveText — no longer links QWindow (docs/ATRAMENT.md, E5).
#include "platform.h"

#include <QGuiApplication>
#include <QWindow>

using namespace Qt::StringLiterals;

namespace brulion::platform {

void endStartupNotification(const QByteArray &startupId)
{
#if defined(Q_OS_LINUX) && !defined(Q_OS_ANDROID)
    if (startupId.isEmpty() || QGuiApplication::platformName() != u"xcb")
        return;
    QWindow window;
    window.setFlags(Qt::ToolTip | Qt::WindowTransparentForInput | Qt::WindowDoesNotAcceptFocus);
    window.setGeometry(-16, -16, 1, 1);
    window.show(); // QXcbScreen::windowShown(): "remove: ID=<DESKTOP_STARTUP_ID>", flushed
    window.close();
#else
    Q_UNUSED(startupId)
#endif
}

} // namespace brulion::platform
