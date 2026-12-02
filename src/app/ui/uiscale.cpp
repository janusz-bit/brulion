#include "uiscale.h"

#include <QGuiApplication>
#include <QWindow>
#include <QtGui/private/qhighdpiscaling_p.h>
#include <qpa/qplatformwindow.h>
#include <qpa/qwindowsysteminterface.h>

namespace brulion::ui {

namespace {

qreal s_applied = 1.0;
QtMessageHandler s_previousHandler = nullptr;

void dropScaleWarning(QtMsgType type, const QMessageLogContext &context, const QString &message)
{
    if (type == QtWarningMsg && message.startsWith(u"QHighDpiScaling::setFactor"))
        return;
    if (s_previousHandler)
        s_previousHandler(type, context, message);
}

} // namespace

bool applyInterfaceScale(qreal factor)
{
    if (!(factor > 0))
        factor = 1.0;
    if (qFuzzyCompare(factor, s_applied))
        return false;
    s_applied = factor;
    const QList<QWindow *> windows = QGuiApplication::allWindows();
    // Qt warns "Should only be called when no windows exist": the open windows are told below,
    // which is what the warning is about — kept out of the event log.
    s_previousHandler = qInstallMessageHandler(dropScaleWarning);
    QHighDpiScaling::setGlobalFactor(factor);
    qInstallMessageHandler(s_previousHandler);
    s_previousHandler = nullptr;
    // Open windows keep their size in pixels: their logical size and device pixel ratio follow
    // the new factor, so the scene is laid out and drawn again at the new size — as when a window
    // moves to a screen of another scale.
    using Wsi = QWindowSystemInterface;
    for (QWindow *window : windows) {
        if (!window->handle())
            continue;
        Wsi::handleWindowDevicePixelRatioChanged<Wsi::SynchronousDelivery>(window);
        Wsi::handleGeometryChange<Wsi::SynchronousDelivery>(window, window->handle()->geometry());
    }
    return true;
}

qreal appliedInterfaceScale()
{
    return s_applied;
}

} // namespace brulion::ui
