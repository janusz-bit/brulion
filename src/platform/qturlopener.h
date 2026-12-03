#pragma once

namespace brulion::platform {

/// Installs QDesktopServices::openUrl — the Qt app's way to the browser and the file manager — as
/// the app's opener (openurl.h); needs a QGuiApplication. main.cpp calls it. Its own file: what links
/// only openurl.h (the app's entry without Qt Quick) never links QDesktopServices.
void installQtUrlOpener();

} // namespace brulion::platform
