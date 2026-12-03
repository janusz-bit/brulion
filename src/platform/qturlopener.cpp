#include "qturlopener.h"

#include "openurl.h"

#include <QDesktopServices>

namespace brulion::platform {

void installQtUrlOpener()
{
    setUrlOpener([](const QUrl &url) { return QDesktopServices::openUrl(url); });
}

} // namespace brulion::platform
