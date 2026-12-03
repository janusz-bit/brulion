#pragma once

namespace brulion::platform {

/// Installs QClipboard's — the Qt app's clipboard — as the app's (clipboard.h), once; needs a
/// QGuiApplication. main.cpp calls it, and so does a test that copies or pastes. Its own file:
/// what links only clipboard.h (the app's entry without Qt Quick) never links QClipboard.
void installQtClipboard();

} // namespace brulion::platform
