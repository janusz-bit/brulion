#pragma once
// Programs the Linux platforms start for the desktop's services: xdg-open for a URL the app hands
// over (Platform::openUrl — the browser, the mail client, the file manager).
#include <string>
#include <vector>

namespace brulion::atrament::freedesktop {

// Starts `argv` (argv[0] looked up on PATH) detached, as QProcess::startDetached: in a session of its
// own, a grandchild of this process — never our zombie, never stopped with us —, with no signal
// blocked and SIGPIPE as programs expect it. True once it runs; false when it could not be started
// (not on PATH, not runnable, no process left).
bool startDetached(const std::vector<std::string> &argv);

// `url` handed to xdg-open (xdg-utils: the desktop's app for it; inside Flatpak, its xdg-open asks
// the portal). False: empty, starting with '-' (never an option of xdg-open's), or xdg-open could
// not be started.
bool openWithXdgOpen(const std::string &url);

} // namespace brulion::atrament::freedesktop
