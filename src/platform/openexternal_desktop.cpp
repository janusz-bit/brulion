// openexternal.h on the desktop (Linux, Windows): the file's default app, by the app's URL opener
// (openurl.h: QDesktopServices, or the Atrament entry's platform).
#include "openexternal.h"
#include "openurl.h"

#include <QUrl>

namespace brulion::platform::detail {

OpenResult openFileExternallyNow(const QString &absolutePath, const QString &, const QString &, const QByteArray &)
{
    return openUrl(QUrl::fromLocalFile(absolutePath)) ? OpenResult::Opened : OpenResult::Failed;
}

} // namespace brulion::platform::detail
