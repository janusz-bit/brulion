#pragma once

#include <QUrl>

#include <functional>

namespace brulion::platform {

/// A URL handed to the system's app for it — the browser or the mail client for a note's link, the
/// file manager for a folder (a backup's, the logs'), a PDF's viewer (openexternal_desktop.cpp) — by
/// the app's opener: QDesktopServices in the Qt app (main.cpp, qturlopener.h), Atrament's platform
/// in the app's entry without Qt Quick (appentry.cpp: xdg-open, ShellExecute, Android's
/// ACTION_VIEW) — docs/ATRAMENT.md, E5. The caller decides what may be opened (Workspace::openUrl:
/// http, https and mailto from notes, never file: or a program's scheme).
using UrlOpener = std::function<bool(const QUrl &)>;

/// The opener from now on; an empty one: none.
void setUrlOpener(UrlOpener opener);
/// `url` handed over by the opener; false when it was not (none installed — tests —, an invalid URL,
/// nothing on the system took it).
bool openUrl(const QUrl &url);

} // namespace brulion::platform
